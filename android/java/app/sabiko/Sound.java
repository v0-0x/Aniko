package app.sabiko;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioManager;

/**
 * Whose turn it is to be heard: Sabiko pauses when another app plays
 * something, or the headphones are pulled out.
 */
@SuppressWarnings("deprecation") // What came instead needs Android 8.
final class Sound implements AudioManager.OnAudioFocusChangeListener {
    private final Context context;
    private final AudioManager manager;
    private final Runnable pause;
    private final BroadcastReceiver unplugged = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            pause.run();
        }
    };
    private boolean isOurs;

    Sound(Context context, Runnable pause) {
        this.context = context;
        this.pause = pause;
        manager = (AudioManager) context.getSystemService(Context.AUDIO_SERVICE);
    }

    void take() {
        if (isOurs || manager == null) return;
        manager.requestAudioFocus(this, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN);
        context.registerReceiver(unplugged, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
        isOurs = true;
    }

    void leave() {
        if (!isOurs) return;
        isOurs = false;
        manager.abandonAudioFocus(this);
        context.unregisterReceiver(unplugged);
    }

    @Override
    public void onAudioFocusChange(int change) {
        boolean isLost = change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT;
        if (!isLost) return;
        pause.run();
        // Playing on takes it again.
        if (change == AudioManager.AUDIOFOCUS_LOSS) leave();
    }
}
