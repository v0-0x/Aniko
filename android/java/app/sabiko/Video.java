package app.sabiko;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.system.ErrnoException;
import android.system.Os;
import android.util.Log;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;

import dev.jdtech.mpv.MPVLib;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Arrays;
import java.util.List;

/**
 * mpv, playing on a surface behind the page, which has the controls over it.
 * The page's own player reads neither the files nor the subtitles that anime
 * come with.
 *
 * The page says what to do as JSON (page/native.js), and hears what changed
 * in mpv's own words.
 */
final class Video implements SurfaceHolder.Callback, MPVLib.EventObserver, MPVLib.LogObserver {
    /** Where what's played is asked for; nothing else is opened. */
    private static final String VIDEOS = "/api/video/";

    // mpv's client.h
    private static final int STRING = 1;
    private static final int FLAG = 3;
    private static final int WHOLE = 4;
    private static final int NUMBER = 5;
    private static final int FILE_LOADED = 8;
    private static final int ENDED = 0;
    private static final int FAILED = 4;

    /** How often the page hears where it is, in milliseconds. */
    private static final int EVERY = 250;

    private static final String[][] OPTIONS = {
        {"profile", "fast"},
        {"vo", "gpu"},
        {"gpu-context", "android"},
        {"opengl-es", "yes"},
        // The first needs Android 8; without the device's decoder it's slow.
        {"hwdec", "mediacodec,mediacodec-copy"},
        {"hwdec-codecs", "h264,hevc,mpeg4,mpeg2video,vp8,vp9,av1"},
        {"ao", "audiotrack,opensles"},
        {"volume-max", "300"},
        {"cache", "yes"},
        // A stick for a TV has one gigabyte for everything.
        {"demuxer-max-bytes", "67108864"},
        {"demuxer-max-back-bytes", "33554432"},
        {"force-window", "no"},
        {"idle", "yes"},
        {"input-default-bindings", "no"},
        {"osd-level", "0"},
        // Styled subtitles look as they were made.
        {"sub-ass-override", "no"},
        {"sub-font", "Inter Subtitles"},
        {"ytdl", "no"},
    };

    /** What the page may set. */
    private static final List<String> SETTABLE = Arrays.asList(
            "pause", "mute", "volume", "speed", "aid", "sid", "sub-delay", "sub-scale", "sub-pos",
            "sub-border-style", "sub-back-color", "sub-border-size", "sub-shadow-offset");

    /** What the page shows of how it plays. */
    private static final String[] FACTS = {
        "video-codec", "hwdec-current", "audio-codec-name", "video-bitrate",
        "container-fps", "frame-drop-count", "decoder-frame-drop-count", "demuxer-cache-duration",
    };

    interface Page {
        void hear(String json);
    }

    private final Context context;
    private final Program program;
    private final Page page;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final SurfaceView surface;
    private final Sound sound;

    private MPVLib mpv;
    private boolean hasSurface;
    /** Which of the page's videos plays. */
    private long current;
    /** What's to be loaded as soon as there's a surface. */
    private String waiting;
    private long toldPlace;
    private String lastError = "";

    Video(Context context, Program program, Page page) {
        this.context = context;
        this.program = program;
        this.page = page;
        this.sound = new Sound(context, () -> set("pause", "yes"));
        surface = new SurfaceView(context);
        surface.setVisibility(View.GONE);
        surface.getHolder().addCallback(this);
    }

    View view() {
        return surface;
    }

    /** mpv needs Android 7: before that, the page plays what it can itself. */
    static boolean isAvailable() {
        try {
            return MPVLib.Companion != null;
        } catch (LinkageError e) {
            Log.w(Program.TAG, "mpv doesn't run here: " + e.getMessage());
            return false;
        }
    }

    // --- what the page asks for ---------------------------------------------

    void ask(String json) {
        try {
            JSONObject ask = new JSONObject(json);
            if ("open".equals(ask.getString("do"))) open(ask);
            else if (mpv != null && ask.getLong("id") == current) follow(ask);
        } catch (JSONException e) {
            Log.w(Program.TAG, "the page asked for something odd: " + e.getMessage());
        }
    }

    private void open(JSONObject ask) throws JSONException {
        String path = ask.getString("path");
        if (!path.startsWith(VIDEOS)) return;
        if (mpv == null && !start()) return;
        current = ask.getLong("id");
        lastError = "";
        mpv.setPropertyString("start", String.valueOf(ask.getDouble("at")));
        mpv.setPropertyBoolean("pause", false);
        waiting = Program.ADDRESS + path;
        surface.setVisibility(View.VISIBLE);
        surface.setKeepScreenOn(true);
        sound.take();
        load();
    }

    private void follow(JSONObject ask) throws JSONException {
        switch (ask.getString("do")) {
            case "set":
                if (SETTABLE.contains(ask.getString("name"))) set(ask.getString("name"), ask.getString("value"));
                break;
            case "seek":
                mpv.command(new String[] {"seek", String.valueOf(ask.getDouble("at")), "absolute"});
                break;
            case "subtitles":
                addSubtitles(ask);
                break;
            case "close":
                close();
                break;
            default:
                break;
        }
    }

    /** Those of a file the user chose are given as text, and shown at once. */
    private void addSubtitles(JSONObject ask) throws JSONException {
        boolean isChosen = ask.has("text");
        if (!isChosen && !ask.getString("path").startsWith(VIDEOS)) return;
        String from = isChosen ? "memory://" + ask.getString("text") : Program.ADDRESS + ask.getString("path");
        mpv.command(new String[] {"sub-add", from, isChosen ? "select" : "auto",
            ask.getString("title"), ask.getString("lang")});
    }

    private void set(String name, String value) {
        if (mpv == null) return;
        mpv.setPropertyString(name, value);
        if (!name.equals("pause")) return;
        boolean isPaused = value.equals("yes");
        surface.setKeepScreenOn(!isPaused);
        if (!isPaused) sound.take();
    }

    void pause() {
        set("pause", "yes");
    }

    void close() {
        if (current == 0) return;
        mpv.command(new String[] {"stop"});
        waiting = null;
        current = 0;
        surface.setKeepScreenOn(false);
        surface.setVisibility(View.GONE);
        sound.leave();
    }

    /** How it plays, for the page to show. */
    String facts() {
        JSONObject facts = new JSONObject();
        MPVLib mpv = this.mpv;
        if (mpv == null) return "{}";
        try {
            for (String name : FACTS) facts.put(name, mpv.getPropertyString(name));
        } catch (JSONException e) {
            Log.w(Program.TAG, "facts: " + e.getMessage());
        }
        return facts.toString();
    }

    // --- mpv ------------------------------------------------------------------

    private boolean start() {
        MPVLib made = MPVLib.create(context);
        if (made == null) {
            tell("failed", "Android's memory is full.");
            return false;
        }
        mpv = made;
        for (String[] option : OPTIONS) mpv.setOptionString(option[0], option[1]);
        File dir = new File(context.getFilesDir(), "mpv");
        // They go on without theirs.
        giveOwnFont(new File(dir, "fonts"));
        if (giveFont(dir)) {
            mpv.setOptionString("config", "yes");
            mpv.setOptionString("config-dir", dir.getPath());
        }
        mpv.init();
        mpv.setPropertyString("http-header-fields", Program.KEY_HEADER + ": " + program.key);
        mpv.addObserver(this);
        mpv.addLogObserver(this);
        mpv.requestLogMessages("error");
        observe(NUMBER, "time-pos", "duration", "demuxer-cache-time");
        observe(FLAG, "pause", "paused-for-cache", "seeking");
        observe(WHOLE, "dwidth", "dheight");
        observe(STRING, "track-list");
        return true;
    }

    private void observe(int format, String... names) {
        for (String name : names) mpv.observeProperty(name, format);
    }

    /** The letters of subtitles that bring no font. */
    private void giveOwnFont(File dir) {
        File font = new File(dir, "Subtitles.ttf");
        if (font.exists() || (!dir.isDirectory() && !dir.mkdirs())) return;
        File part = new File(dir, "part");
        try (InputStream from = context.getAssets().open(font.getName());
                OutputStream to = new FileOutputStream(part)) {
            byte[] bytes = new byte[8192];
            for (int read = from.read(bytes); read >= 0; read = from.read(bytes)) to.write(bytes, 0, read);
        } catch (IOException e) {
            Log.w(Program.TAG, "font: " + e.getMessage());
            return;
        }
        if (!part.renameTo(font)) Log.w(Program.TAG, "font: it can't be renamed");
    }

    /**
     * The letters that one doesn't have: mpv can't ask Android for them. The
     * first knows Japanese too.
     */
    private static boolean giveFont(File dir) {
        File font = new File(dir, "subfont.ttf");
        if (font.exists()) return true;
        if (!dir.isDirectory() && !dir.mkdirs()) return false;
        for (String name : new String[] {"NotoSansCJK-Regular.ttc", "Roboto-Regular.ttf"}) {
            File system = new File("/system/fonts", name);
            if (!system.canRead()) continue;
            try {
                Os.symlink(system.getPath(), font.getPath());
                return true;
            } catch (ErrnoException e) {
                Log.w(Program.TAG, "font: " + e.getMessage());
            }
        }
        return false;
    }

    private void load() {
        if (waiting == null || !hasSurface) return;
        mpv.command(new String[] {"loadfile", waiting});
        waiting = null;
    }

    void destroy() {
        close();
        if (mpv == null) return;
        mpv.removeObserver(this);
        mpv.removeLogObserver(this);
        mpv.destroy();
        mpv = null;
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        hasSurface = true;
        if (mpv == null) return;
        mpv.attachSurface(holder.getSurface());
        mpv.setPropertyString("force-window", "yes");
        mpv.setPropertyString("vo", "gpu");
        load();
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (mpv != null) mpv.setPropertyString("android-surface-size", width + "x" + height);
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        hasSurface = false;
        if (mpv == null) return;
        // Android takes it back once this returns.
        mpv.setPropertyString("vo", "null");
        mpv.setPropertyString("force-window", "no");
        mpv.detachSurface();
    }

    // --- what it says, on a thread of its own -------------------------------

    @Override
    public void event(int event) {
        if (event == FILE_LOADED) tell("loaded", true);
    }

    @Override
    public void eventEndFile(int reason, int error) {
        if (reason == ENDED) tell("ended", true);
        else if (reason == FAILED) tell("failed", lastError);
    }

    @Override
    public void eventProperty(String name) {
        tell(name, JSONObject.NULL);
    }

    @Override
    public void eventProperty(String name, long value) {
        tell(name, value);
    }

    @Override
    public void eventProperty(String name, double value) {
        // It changes with every picture.
        long now = System.currentTimeMillis();
        if (name.equals("time-pos")) {
            if (now - toldPlace < EVERY && now >= toldPlace) return;
            toldPlace = now;
        }
        tell(name, value);
    }

    @Override
    public void eventProperty(String name, boolean value) {
        // Where it is then has to be known at once.
        if (name.equals("seeking")) toldPlace = 0;
        tell(name, value);
    }

    @Override
    public void eventProperty(String name, String value) {
        tell(name, value);
    }

    @Override
    public void logMessage(String from, int level, String text) {
        lastError = text.trim();
        Log.w(Program.TAG, "mpv: " + from + ": " + lastError);
    }

    private void tell(String name, Object value) {
        main.post(() -> {
            if (current == 0) return;
            try {
                JSONObject event = new JSONObject().put("id", current).put("name", name).put("value", value);
                page.hear(event.toString());
            } catch (JSONException e) {
                // A number that isn't one.
                Log.w(Program.TAG, name + ": " + e.getMessage());
            }
        });
    }
}
