package app.sabiko;

import android.content.Context;
import android.util.Log;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.Map;
import java.util.TimeZone;

/**
 * Sabiko itself: the same program as on a computer, without a window. It's
 * packed as if it was a library, as Android only runs what it unpacked itself.
 */
final class Program {
    static final int PORT = 43311;
    static final String ADDRESS = "http://127.0.0.1:" + PORT;
    static final String KEY_HEADER = "x-sabiko-key";
    static final String TAG = "sabiko";
    private static final String FILE = "libsabiko.so";
    private static final int KEPT_LINES = 12;

    /** What the program says once the port is its own (src/serve.rs). */
    private static final String LISTENS = "Sabiko's page: http://localhost:" + PORT;

    private static Program instance;

    /** Whether there's a screen that shows it. Only used on the main thread. */
    boolean isShown;

    /**
     * Every app here reaches 127.0.0.1, so the program only answers who shows
     * this. Each start has a new one: if the program ended by itself, a page
     * that's still open may show the last one to another app on its port.
     */
    volatile String key;

    private final Context context;
    private final ArrayDeque<String> said = new ArrayDeque<>();
    private Process process;
    /** Open as long as the app lives: the program ends once it's closed. */
    private OutputStream input;
    private Thread listener;
    /** The one that said it listens. */
    private volatile Process listening;

    private Program(Context context) {
        this.context = context.getApplicationContext();
    }

    static synchronized Program of(Context context) {
        if (instance == null) instance = new Program(context);
        return instance;
    }

    File file() {
        return new File(context.getApplicationInfo().nativeLibraryDir, FILE);
    }

    synchronized Process process() {
        return process;
    }

    synchronized boolean isRunning() {
        return process != null && exitCode(process) == null;
    }

    /** What a process ended with, or null while it runs. */
    static Integer exitCode(Process process) {
        try {
            return process.exitValue();
        } catch (IllegalThreadStateException e) {
            return null;
        }
    }

    /** Starts it unless it runs. Takes a while if an earlier one still ends. */
    synchronized void start() throws IOException, InterruptedException {
        if (isRunning()) return;
        if (!file().isFile()) throw new IOException("Android didn't unpack it: " + file() + " isn't there.");
        if (!waitForPort()) {
            endEarlierOnes();
            waitForPort();
        }
        key = Secret.make();
        ProcessBuilder builder = new ProcessBuilder(
                file().getPath(), "serve", "--port", String.valueOf(PORT), "--until-input-ends");
        builder.directory(context.getFilesDir()).redirectErrorStream(true);
        setUp(builder.environment());
        synchronized (said) {
            said.clear();
        }
        process = builder.start();
        input = process.getOutputStream();
        Process started = process;
        listener = new Thread(() -> listen(started), "program-output");
        listener.setDaemon(true);
        listener.start();
    }

    /** Where it keeps everything of the user's. */
    static File data(Context context) {
        return new File(context.getFilesDir(), "sabiko");
    }

    void setUp(Map<String, String> environment) {
        File cache = context.getCacheDir();
        environment.put("HOME", context.getFilesDir().getPath());
        environment.put("TMPDIR", cache.getPath());
        environment.put("SABIKO_DATA_DIR", data(context).getPath());
        environment.put("XDG_CACHE_HOME", cache.getPath());
        environment.put("TZ", TimeZone.getDefault().getID());
        // Android's own loader doesn't look next to the program.
        environment.put("LD_LIBRARY_PATH", file().getParent());
        environment.put("SABIKO_KEY", key);
        environment.put("SABIKO_DEVICE_NAME", Device.name(context));
    }

    private void listen(Process process) {
        try (BufferedReader lines = new BufferedReader(
                new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
            for (String line = lines.readLine(); line != null; line = lines.readLine()) {
                Log.i(TAG, line);
                if (line.equals(LISTENS)) listening = process;
                synchronized (said) {
                    said.addLast(line);
                    if (said.size() > KEPT_LINES) said.removeFirst();
                }
            }
        } catch (IOException e) {
            Log.w(TAG, "its output can't be read: " + e.getMessage());
        }
    }

    /** The last lines it wrote: all of them, if it ended. */
    String lastLines() {
        Thread reading;
        synchronized (this) {
            reading = isRunning() ? null : listener;
        }
        try {
            if (reading != null) reading.join(2000);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        synchronized (said) {
            StringBuilder text = new StringBuilder();
            for (String line : said) text.append(line).append('\n');
            return text.toString().trim();
        }
    }

    /** Lets it save what it has and end; it's ended if that takes long. */
    synchronized void stop() {
        Process ending = process;
        OutputStream last = input;
        process = null;
        input = null;
        if (ending == null) return;
        new Thread(() -> {
            try {
                last.close();
                for (int i = 0; i < 50 && exitCode(ending) == null; i++) Thread.sleep(100);
            } catch (IOException | InterruptedException e) {
                Log.w(TAG, "it couldn't be asked to end: " + e.getMessage());
            }
            ending.destroy();
        }, "program-end").start();
    }

    /** Whether it answers. */
    boolean isReady() {
        return ask("/api/status") != null;
    }

    /**
     * What it answers, or null when it doesn't. Another app that has the port
     * never sees the key.
     */
    JSONObject ask(String path) {
        Process mine = process();
        if (mine == null || listening != mine) return null;
        HttpURLConnection connection = null;
        try {
            connection = (HttpURLConnection) new URL(ADDRESS + path).openConnection();
            connection.setRequestProperty(KEY_HEADER, key);
            connection.setConnectTimeout(1000);
            connection.setReadTimeout(2000);
            try (InputStream answer = connection.getInputStream()) {
                ByteArrayOutputStream all = new ByteArrayOutputStream();
                byte[] some = new byte[4096];
                for (int n = answer.read(some); n >= 0; n = answer.read(some)) all.write(some, 0, n);
                return new JSONObject(all.toString("UTF-8"));
            }
        } catch (IOException | JSONException e) {
            return null;
        } finally {
            if (connection != null) connection.disconnect();
        }
    }

    /** Waits ten seconds for the port. Gives whether it's free. */
    private static boolean waitForPort() throws InterruptedException {
        for (int i = 0; i < 40; i++) {
            if (!isPortTaken()) return true;
            Thread.sleep(250);
        }
        return false;
    }

    private static boolean isPortTaken() {
        try (Socket socket = new Socket()) {
            socket.connect(new InetSocketAddress("127.0.0.1", PORT), 300);
            return true;
        } catch (IOException e) {
            return false;
        }
    }

    /** Ends what an earlier run of the app left, if it hangs. */
    private static void endEarlierOnes() {
        File[] all = new File("/proc").listFiles();
        if (all == null) return;
        for (File one : all) {
            // Those of other apps can't be read.
            if (!one.getName().matches("\\d+") || !commandOf(one).contains("/" + FILE)) continue;
            Log.w(TAG, "ending one from before: " + one.getName());
            android.os.Process.killProcess(Integer.parseInt(one.getName()));
        }
    }

    private static String commandOf(File process) {
        byte[] start = new byte[512];
        try (FileInputStream command = new FileInputStream(new File(process, "cmdline"))) {
            int length = command.read(start);
            return length > 0 ? new String(start, 0, length, StandardCharsets.UTF_8) : "";
        } catch (IOException e) {
            return "";
        }
    }
}
