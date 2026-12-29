package app.sabiko;

import android.annotation.TargetApi;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.util.Log;

import org.json.JSONObject;

/**
 * Keeps the app going while the program saves episodes from a computer, also
 * with the screen off: Android soon ends what nobody sees. It says how far
 * that is in a notification, and goes once there's nothing left to save.
 */
public final class Saving extends Service {
    private static final String CHANNEL = "saving";
    private static final int NOTIFICATION = 1;
    private static final int LOOK_EVERY = 1_000;

    /** How long a computer that's away is waited for. After that, it goes on when the app is opened. */
    private static final int PATIENCE = 5 * 60_000;

    private static boolean isRunning;

    private final Handler main = new Handler(Looper.getMainLooper());
    private Program program;
    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock wifi;
    private boolean isLooking;
    private int lastStart;
    /** When something was saved last. */
    private long savedAt;

    /** To be called while the app is seen: Android doesn't allow it later. */
    static void start(Context context) {
        if (isRunning) return;
        // One is made here for the packer to see that it's used: it leaves out
        // what only Android makes, which makes its own.
        Intent intent = new Intent(context, new Saving().getClass());
        try {
            if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent);
            else context.startService(intent);
        } catch (IllegalStateException e) {
            Log.w(Program.TAG, "saving goes on only while the app is open: " + e.getMessage());
        }
    }

    static boolean isRunning() {
        return isRunning;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        isRunning = true;
        program = Program.of(this);
        if (Build.VERSION.SDK_INT >= 26) addChannel();
        PowerManager power = (PowerManager) getSystemService(Context.POWER_SERVICE);
        awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "sabiko:saving");
        awake.acquire();
        WifiManager network = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
        if (network != null) {
            wifi = network.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "sabiko:saving");
            wifi.acquire();
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        lastStart = id;
        savedAt = System.currentTimeMillis();
        startForeground(NOTIFICATION, describe("Saving episodes", "", -1));
        if (!isLooking) {
            isLooking = true;
            look();
        }
        // Without the program there's nothing to go on with.
        return START_NOT_STICKY;
    }

    private void look() {
        new Thread(() -> {
            JSONObject now = program.ask("/api/saved/now");
            main.post(() -> show(now));
        }, "saving").start();
    }

    /** `now` is null when the program doesn't answer, as it may be busy or gone. */
    private void show(JSONObject now) {
        long time = System.currentTimeMillis();
        boolean isSaving = now != null && now.optBoolean("isSaving");
        boolean isLeft = now == null ? program.isRunning() : isSaving || now.optBoolean("isWaiting");
        if (isSaving) savedAt = time;
        if (!isLeft || time - savedAt > PATIENCE) {
            isLooking = false;
            // Not if it was started again meanwhile: that comes next.
            stopSelf(lastStart);
            return;
        }
        if (now != null) {
            int percent = isSaving ? now.optInt("percent") : -1;
            Notification notification = describe(now.optString("title"), now.optString("text"), percent);
            manager().notify(NOTIFICATION, notification);
        }
        main.postDelayed(this::look, LOOK_EVERY);
    }

    private NotificationManager manager() {
        return (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
    }

    @TargetApi(26)
    private void addChannel() {
        NotificationChannel channel = new NotificationChannel(CHANNEL, "Saving episodes", NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        manager().createNotificationChannel(channel);
    }

    @SuppressWarnings("deprecation") // What came instead needs Android 8.
    private Notification describe(String title, String text, int percent) {
        int flags = Build.VERSION.SDK_INT >= 23 ? PendingIntent.FLAG_IMMUTABLE : 0;
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), flags);
        Notification.Builder builder = Build.VERSION.SDK_INT >= 26
                ? new Notification.Builder(this, CHANNEL)
                : new Notification.Builder(this).setPriority(Notification.PRIORITY_LOW);
        return builder
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle(title)
                .setContentText(text)
                .setProgress(percent < 0 ? 0 : 100, Math.max(0, percent), false)
                .setContentIntent(open)
                .setOnlyAlertOnce(true)
                .setOngoing(true)
                .build();
    }

    @Override
    public void onDestroy() {
        isRunning = false;
        main.removeCallbacksAndMessages(null);
        awake.release();
        if (wifi != null) wifi.release();
        // The app may have been closed meanwhile.
        if (!program.isShown) program.stop();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
