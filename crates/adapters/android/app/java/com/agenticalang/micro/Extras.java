package com.agenticalang.micro;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.VibrationEffect;
import android.os.Vibrator;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

/**
 * The Java side of the {@code Phone} host module ({@code boards/android/phone.agc},
 * {@code src/extras.rs}): opening a url, sharing text, the clipboard, a
 * vibration and the motion sensors, all of which the phone does with no
 * permission to ask for. Made in {@code Native.start} with the application
 * context, like {@code Store}; the calls come from the VM thread, except
 * the sensor readings, which {@code SensorManager} hands to the listener
 * on the main handler and the listener passes straight to {@code Native}.
 * Nothing an intent, the clipboard or the vibrator refuses crosses JNI:
 * it is quietly not done. The one exception is a clipboard read with
 * nothing to give, answered -1 as {@code src/extras.rs} expects.
 */
final class Extras implements SensorEventListener {
    // A null context (as in TcpCheck, which never calls these) makes every
    // method a no-op: the services are only asked for when something asks.
    private final Context context;
    private SensorManager sensors;
    private Sensor accelerometer;
    private Sensor gyroscope;
    private boolean listening;

    Extras(Context context) {
        this.context = context;
    }

    private SensorManager sensors() {
        if (sensors == null && context != null) {
            sensors = (SensorManager) context.getSystemService(Context.SENSOR_SERVICE);
            if (sensors != null) {
                accelerometer = sensors.getDefaultSensor(Sensor.TYPE_ACCELEROMETER);
                gyroscope = sensors.getDefaultSensor(Sensor.TYPE_GYROSCOPE);
            }
        }
        return sensors;
    }

    /** Kinds of {@code Native.sensor}, as in {@code src/surface.rs}. */
    private static final int ACCELEROMETER = 0;
    private static final int GYROSCOPE = 1;

    private static String text(ByteBuffer in) {
        byte[] bytes = new byte[in.remaining()];
        in.get(bytes);
        return new String(bytes, StandardCharsets.UTF_8);
    }

    /** Opens {@code url} (UTF-8) as a link, where an app takes it. */
    void openUrl(ByteBuffer in) {
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(text(in)));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            context.startActivity(intent);
        } catch (RuntimeException ignored) {
            // No app for it, or a url that is not one: nothing opens.
        }
    }

    /** Shares {@code text} (UTF-8) through the phone's own chooser. */
    void shareText(ByteBuffer in) {
        try {
            Intent intent = new Intent(Intent.ACTION_SEND);
            intent.setType("text/plain");
            intent.putExtra(Intent.EXTRA_TEXT, text(in));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            context.startActivity(Intent.createChooser(intent, null));
        } catch (RuntimeException ignored) {
            // Nothing to share with: nothing is shared.
        }
    }

    /** Puts {@code text} (UTF-8) on the clipboard. */
    void clipboardSet(ByteBuffer in) {
        try {
            ClipboardManager clipboard = clipboard();
            if (clipboard != null) {
                clipboard.setPrimaryClip(ClipData.newPlainText("text", text(in)));
            }
        } catch (RuntimeException ignored) {
            // The clipboard refused: nothing is copied.
        }
    }

    /**
     * Copies what is on the clipboard into {@code out} as UTF-8, cut at
     * its length, and gives how many bytes it wrote; -1 when the phone
     * gives nothing (nothing there, or the app is in the background).
     */
    int clipboardGet(ByteBuffer out) {
        try {
            ClipboardManager clipboard = clipboard();
            ClipData clip = clipboard == null ? null : clipboard.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) {
                return -1;
            }
            CharSequence value = clip.getItemAt(0).coerceToText(context);
            if (value == null) {
                return -1;
            }
            byte[] bytes = value.toString().getBytes(StandardCharsets.UTF_8);
            int written = Math.min(bytes.length, out.remaining());
            out.put(bytes, 0, written);
            return written;
        } catch (RuntimeException ignored) {
            return -1;
        }
    }

    /** Vibrates for {@code ms} milliseconds; 0 does nothing. */
    void vibrate(long ms) {
        try {
            Vibrator vibrator = (Vibrator) context.getSystemService(Context.VIBRATOR_SERVICE);
            if (ms > 0 && vibrator != null && vibrator.hasVibrator()) {
                vibrator.vibrate(VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE));
            }
        } catch (RuntimeException ignored) {
            // No vibration to be had: the call simply passes.
        }
    }

    /** Asks for the accelerometer and gyroscope readings, or stops them. */
    void sensors(int on) {
        boolean wanted = on != 0;
        if (wanted == listening) {
            return;
        }
        listening = wanted;
        try {
            SensorManager manager = sensors();
            if (manager == null) {
                return;
            }
            if (wanted) {
                Handler main = new Handler(Looper.getMainLooper());
                if (accelerometer != null) {
                    manager.registerListener(
                            this, accelerometer, SensorManager.SENSOR_DELAY_GAME, main);
                }
                if (gyroscope != null) {
                    manager.registerListener(
                            this, gyroscope, SensorManager.SENSOR_DELAY_GAME, main);
                }
            } else {
                manager.unregisterListener(this);
            }
        } catch (RuntimeException ignored) {
            // The sensors refused: no readings come.
        }
    }

    /** Stops the sensors, once the program is over. */
    void release() {
        sensors(0);
    }

    @Override
    public void onSensorChanged(SensorEvent event) {
        float[] values = event.values;
        int kind = event.sensor.getType() == Sensor.TYPE_GYROSCOPE ? GYROSCOPE : ACCELEROMETER;
        Native.sensor(kind, values[0], values[1], values[2]);
    }

    @Override
    public void onAccuracyChanged(Sensor sensor, int accuracy) {
        // A change of accuracy changes nothing the program is told.
    }

    private ClipboardManager clipboard() {
        return (ClipboardManager) context.getSystemService(Context.CLIPBOARD_SERVICE);
    }
}
