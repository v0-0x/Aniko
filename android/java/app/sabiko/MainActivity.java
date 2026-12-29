package app.sabiko;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ActivityInfo;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.widget.FrameLayout;

import java.io.IOException;

/**
 * Sabiko on a TV, a phone or a tablet: it runs the same program as a computer
 * does, and shows the page it serves.
 */
public final class MainActivity extends Activity implements PageView.App, PageView.Listener {
    /** How long the program may take to answer. */
    private static final int PATIENCE = 40_000;

    /** How often it's looked whether it still runs. */
    private static final int CHECK_EVERY = 5_000;

    private static final String NOTIFICATIONS = "android.permission.POST_NOTIFICATIONS";

    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable check = this::check;
    private Program program;
    private FrameLayout root;
    private PageView page;
    private StartScreen start;
    private Video video;
    private WifiManager.MulticastLock multicast;
    private boolean isStarting;
    private boolean isOpen;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        program = Program.of(this);
        program.isShown = true;
        root = new FrameLayout(this);
        root.setBackgroundColor(getResources().getColor(R.color.ground));
        video = new Video(this, program, event -> page.call("video", event));
        start = new StartScreen(this, this::retry);
        root.addView(video.view());
        addPage();
        root.addView(start);
        setContentView(root);
        // Without this, Wi-Fi leaves out what computers send to all devices.
        WifiManager wifi = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
        if (wifi != null) {
            multicast = wifi.createMulticastLock("sabiko");
            multicast.acquire();
        }
        startProgram();
    }

    private void addPage() {
        page = new PageView(this, this, this);
        page.setVisibility(View.INVISIBLE);
        root.addView(page, 1);
    }

    // --- starting -------------------------------------------------------------

    private void startProgram() {
        if (isStarting) return;
        isStarting = true;
        isOpen = false;
        page.setVisibility(View.INVISIBLE);
        start.say("Starting Aniko…");
        new Thread(() -> {
            String trouble = waitForProgram();
            main.post(() -> {
                isStarting = false;
                if (trouble == null) page.open(program);
                else fail(trouble);
            });
        }, "program-start").start();
    }

    /** Gives what went wrong, if something did. */
    private String waitForProgram() {
        try {
            program.start();
            long end = System.currentTimeMillis() + PATIENCE;
            while (System.currentTimeMillis() < end) {
                if (program.isReady()) return null;
                if (!program.isRunning()) return Trouble.of(program);
                Thread.sleep(200);
            }
            return "It doesn't answer.\n" + Trouble.of(program);
        } catch (IOException | InterruptedException e) {
            return e.getMessage() + "\n" + Device.describe();
        }
    }

    private void fail(String why) {
        Log.e(Program.TAG, "it couldn't start: " + why);
        start.fail(why);
    }

    private void retry() {
        if (!isOpen) startProgram();
    }

    /** Android ends programs when it needs their memory. */
    private void check() {
        main.removeCallbacks(check);
        if (!isStarting && isOpen && !program.isRunning()) {
            video.close();
            startProgram();
        }
        main.postDelayed(check, CHECK_EVERY);
    }

    @Override
    public void onOpened() {
        isOpen = true;
        page.setVisibility(View.VISIBLE);
        page.requestFocus();
        start.setVisibility(View.GONE);
    }

    @Override
    public void onFailed(String why) {
        if (program.isRunning()) fail("The page couldn't be opened: " + why);
        else startProgram();
    }

    @Override
    public void onLeft() {
        video.close();
        fillScreen(false);
    }

    @Override
    public void onCrashed() {
        onLeft();
        root.removeView(page);
        page.destroy();
        addPage();
        startProgram();
    }

    // --- coming and going -------------------------------------------------------

    @Override
    protected void onResume() {
        super.onResume();
        page.onResume();
        if (isOpen) page.call("resumed", "");
        check();
    }

    @Override
    protected void onPause() {
        main.removeCallbacks(check);
        video.pause();
        if (isOpen) page.call("paused", "");
        page.onPause();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (multicast != null) multicast.release();
        if (isFinishing()) {
            program.isShown = false;
            // Else it ends once everything is saved.
            if (!Saving.isRunning()) program.stop();
        }
        video.destroy();
        page.destroy();
        super.onDestroy();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        Installer.answered(this, intent);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        page.onPicked(request, result, data);
    }

    // --- the remote -------------------------------------------------------------------

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        boolean isDown = event.getAction() == KeyEvent.ACTION_DOWN;
        boolean isHeld = event.getRepeatCount() > 0;
        int code = event.getKeyCode();
        if (code == KeyEvent.KEYCODE_BACK) {
            // Once it's let go: held, it doesn't go back twice.
            if (!isDown && !event.isCanceled()) back();
            return true;
        }
        if (code == KeyEvent.KEYCODE_DPAD_CENTER || code == KeyEvent.KEYCODE_ENTER) {
            if (isDown && !isOpen && !isHeld) {
                retry();
                return true;
            }
            // One press is one press, however long.
            return isDown && isHeld || super.dispatchKeyEvent(event);
        }
        String name = nameOf(code);
        if (name == null) return super.dispatchKeyEvent(event);
        boolean mayRepeat = name.equals("rewind") || name.equals("forward");
        if (isDown && isOpen && (mayRepeat || !isHeld)) page.call("key", "'" + name + "'");
        return true;
    }

    /** What the page calls a key that no web page gets, or null. */
    private static String nameOf(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE:
            case KeyEvent.KEYCODE_HEADSETHOOK:
                return "toggle";
            case KeyEvent.KEYCODE_MEDIA_PLAY:
                return "play";
            case KeyEvent.KEYCODE_MEDIA_PAUSE:
                return "pause";
            case KeyEvent.KEYCODE_MEDIA_STOP:
                return "stop";
            case KeyEvent.KEYCODE_MEDIA_NEXT:
                return "next";
            case KeyEvent.KEYCODE_MEDIA_PREVIOUS:
                return "previous";
            case KeyEvent.KEYCODE_MEDIA_REWIND:
                return "rewind";
            case KeyEvent.KEYCODE_MEDIA_FAST_FORWARD:
                return "forward";
            case KeyEvent.KEYCODE_CAPTIONS:
                return "subtitles";
            case KeyEvent.KEYCODE_MENU:
                return "menu";
            default:
                return null;
        }
    }

    /**
     * Closes what's open in the page, or goes back in it. From its start
     * Sabiko goes to the background, where it can still be reached.
     */
    private void back() {
        if (!isOpen) {
            finish();
            return;
        }
        page.evaluateJavascript("!!(window.sabiko&&sabiko.back())", wentBack -> {
            if (!"true".equals(wentBack)) moveTaskToBack(true);
        });
    }

    // --- what the page asks for ----------------------------------------------------------

    @Override
    public void video(String json) {
        video.ask(json);
    }

    @Override
    public String videoFacts() {
        return video.facts();
    }

    @Override
    public void install() {
        Installer.install(this);
    }

    /** It goes on with the app in the background, and says so. */
    @Override
    public void saving() {
        SharedPreferences asked = getPreferences(MODE_PRIVATE);
        if (Build.VERSION.SDK_INT >= 33 && !Device.isTv(this) && !asked.getBoolean(NOTIFICATIONS, false)) {
            // Once: without them it goes on too.
            asked.edit().putBoolean(NOTIFICATIONS, true).apply();
            requestPermissions(new String[] {NOTIFICATIONS}, 0);
        }
        Saving.start(this);
    }

    /** On a phone, a video is shown sideways and without Android's bars. */
    @SuppressWarnings("deprecation") // What came instead needs Android 11.
    @Override
    public void fillScreen(boolean isFull) {
        if (Device.isTv(this)) return;
        setRequestedOrientation(isFull
                ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                : ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
        getWindow().getDecorView().setSystemUiVisibility(isFull
                ? View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                : View.SYSTEM_UI_FLAG_VISIBLE);
    }
}
