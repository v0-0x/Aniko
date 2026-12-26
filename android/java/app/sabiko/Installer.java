package app.sabiko;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.widget.Toast;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Installs an update that the program downloaded and checked. Android asks
 * the user first, and answers with an intent for {@link MainActivity}.
 */
final class Installer {
    private static final String ANSWER = "app.sabiko.INSTALLED";
    private static final String SECRET = "app.sabiko.SECRET";

    /** Any app can send that intent: ours has this. */
    private static final String OUR_SECRET = Secret.make();

    private static final AtomicBoolean IS_COPYING = new AtomicBoolean();

    private Installer() {
    }

    static void install(Activity activity, String path) {
        File update = new File(path);
        if (!isOurs(activity, update)) {
            say(activity, "That isn't an update of Sabiko.");
            return;
        }
        if (Build.VERSION.SDK_INT >= 26 && !activity.getPackageManager().canRequestPackageInstalls()) {
            askToAllow(activity);
            return;
        }
        // Pressed twice, Android would ask twice.
        if (!IS_COPYING.compareAndSet(false, true)) return;
        say(activity, "Handing the update to Android…");
        Context context = activity.getApplicationContext();
        new Thread(() -> {
            try {
                handOver(context, update);
            } catch (IOException | RuntimeException e) {
                String text = "The update couldn't be installed: " + e.getMessage();
                new Handler(Looper.getMainLooper()).post(() -> say(context, text));
            } finally {
                IS_COPYING.set(false);
            }
        }, "install").start();
    }

    /** Whether it's a package among the app's own files. */
    private static boolean isOurs(Context context, File update) {
        try {
            String own = context.getFilesDir().getCanonicalPath() + File.separator;
            String path = update.getCanonicalPath();
            return path.startsWith(own) && path.endsWith(".apk") && update.isFile();
        } catch (IOException e) {
            return false;
        }
    }

    private static void askToAllow(Activity activity) {
        Uri app = Uri.parse("package:" + activity.getPackageName());
        try {
            activity.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, app));
            say(activity, "Allow Sabiko to install apps, then install the update again.");
        } catch (RuntimeException e) {
            // A Fire TV has it elsewhere.
            new AlertDialog.Builder(activity)
                    .setTitle("Allow Sabiko to install its updates")
                    .setMessage("On a Fire TV it's under Settings › My Fire TV › Developer options › "
                            + "Install unknown apps › Sabiko. Then install the update again.")
                    .setPositiveButton("OK", null)
                    .show();
        }
    }

    private static void handOver(Context context, File update) throws IOException {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams how =
                new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        how.setAppPackageName(context.getPackageName());
        int id = installer.createSession(how);
        try (PackageInstaller.Session session = installer.openSession(id)) {
            try (InputStream from = new FileInputStream(update);
                    OutputStream to = session.openWrite("sabiko.apk", 0, update.length())) {
                byte[] part = new byte[1 << 18];
                for (int length = from.read(part); length > 0; length = from.read(part)) {
                    to.write(part, 0, length);
                }
                session.fsync(to);
            }
            Intent answer = new Intent(context, MainActivity.class)
                    .setAction(ANSWER)
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_NEW_TASK)
                    .putExtra(SECRET, OUR_SECRET);
            int flags = PendingIntent.FLAG_UPDATE_CURRENT;
            // Android adds to it how it went.
            if (Build.VERSION.SDK_INT >= 31) flags |= PendingIntent.FLAG_MUTABLE;
            session.commit(PendingIntent.getActivity(context, id, answer, flags).getIntentSender());
        } catch (IOException | RuntimeException e) {
            installer.abandonSession(id);
            throw e;
        }
    }

    /** Takes in Android's answer, if that's what the intent is. */
    static void answered(Activity activity, Intent intent) {
        if (!ANSWER.equals(intent.getAction())) return;
        if (!Secret.isSame(OUR_SECRET, intent.getStringExtra(SECRET))) return;
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent question = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (question != null) activity.startActivity(question);
            return;
        }
        String text = explain(status, intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
        if (text != null) say(activity, text);
    }

    private static String explain(int status, String detail) {
        switch (status) {
            case PackageInstaller.STATUS_SUCCESS:
            case PackageInstaller.STATUS_FAILURE_ABORTED:
                return null;
            case PackageInstaller.STATUS_FAILURE_CONFLICT:
            case PackageInstaller.STATUS_FAILURE_INCOMPATIBLE:
                return "This update was signed by someone else than the Sabiko here. "
                        + "Uninstall Sabiko, then install the new one.";
            case PackageInstaller.STATUS_FAILURE_STORAGE:
                return "There's no space for the update. Free some, then install it again.";
            case PackageInstaller.STATUS_FAILURE_BLOCKED:
                return "Android blocked the update.";
            default:
                return "The update wasn't installed" + (detail == null ? "." : ": " + detail);
        }
    }

    private static void say(Context context, String text) {
        Toast.makeText(context, text, Toast.LENGTH_LONG).show();
    }
}
