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
import android.os.LocaleList;
import android.os.Looper;
import android.os.VibrationEffect;
import android.os.Vibrator;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Locale;

/**
 * The Java side of the {@code Phone} host module ({@code boards/android/phone.agc},
 * {@code phone.rs} of micro-hosted): opening a url, sharing text, the clipboard, the
 * language, a vibration and the motion sensors, all of which the phone does with no
 * permission to ask for. Made in {@code Native.start} with the application
 * context, like {@code Store}; the calls come from the VM thread, except
 * the sensor readings, which {@code SensorManager} hands to the listener
 * on the main handler and the listener passes straight to {@code Native}.
 * Nothing an intent, the clipboard or the vibrator refuses crosses JNI:
 * it is quietly not done. The exceptions are a clipboard with
 * nothing to give and a language that cannot be read, answered -1 as
 * {@code phone.rs} of micro-hosted expects.
 */
final class Extras implements SensorEventListener {
    // A null context (as in TcpCheck, which never calls these) makes every
    // method a no-op: the services are only asked for when something asks.
    private final Context context;
    private SensorManager sensors;
    private Sensor accelerometer;
    private Sensor gyroscope;
    // `wanted` is what the program asked for; `listening` is only set once
    // registering succeeded, so a refusal can be retried by asking again.
    // `paused` is the activity's: on pause the listener is unregistered
    // and on resume it is registered again only while still wanted.
    private boolean wanted;
    private boolean listening;
    private boolean paused;
    // Serializes the lifecycle calls: `sensors`/`release` come from the VM
    // thread, `paused` from the UI thread. `onSensorChanged` deliberately
    // does not take it: it only hands the reading to `Native.sensor`, and
    // holding it there could invert the lock order against that call.
    private final Object lock = new Object();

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

    /** Kinds of {@code Native.sensor}, as in {@code event.rs} of micro-canvas. */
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
            // The chooser is what the application context starts, so the
            // flag for a new task goes on it, not on the intent inside.
            Intent chooser = Intent.createChooser(intent, null);
            chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            context.startActivity(chooser);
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
     * Copies the text on the clipboard into {@code out} as UTF-8, cut at
     * its length, and gives how many bytes it wrote; -1 when the phone
     * gives no text (nothing there, a clip that is not text, or the app
     * in the background). Only the item's own text is read: coercing a
     * uri item to text could make the phone load it.
     */
    int clipboardGet(ByteBuffer out) {
        try {
            ClipboardManager clipboard = clipboard();
            ClipData clip = clipboard == null ? null : clipboard.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) {
                return -1;
            }
            CharSequence value = clip.getItemAt(0).getText();
            if (value == null) {
                return -1;
            }
            byte[] bytes = boundedUtf8(value, out.remaining());
            out.put(bytes);
            return bytes.length;
        } catch (RuntimeException ignored) {
            return -1;
        }
    }

    /**
     * Writes the tag of the user's language into {@code out} and gives its
     * length, or -1 when it does not fit or cannot be read; no language is
     * "und". The process keeps the list up to date, with the language of this
     * app first if it has its own. {@code Locale.getDefault} is not it: Android may pick there a later
     * language of the user, one that the resources of the app have.
     */
    int language(ByteBuffer out) {
        try {
            byte[] bytes = tag(LocaleList.getDefault().get(0)).getBytes(StandardCharsets.UTF_8);
            out.put(bytes);
            return bytes.length;
        } catch (RuntimeException ignored) {
            return -1;
        }
    }

    /** The BCP 47 tag of {@code first}, "und" for the null of an empty list. */
    static String tag(Locale first) {
        return first == null ? "und" : first.toLanguageTag();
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

    /**
     * The UTF-8 of {@code value}, cut at {@code limit} bytes at a whole
     * character. The bound is applied while encoding, so a long clipboard
     * text is never turned into bytes or a string past the limit.
     */
    static byte[] boundedUtf8(CharSequence value, int limit) {
        java.io.ByteArrayOutputStream out =
                new java.io.ByteArrayOutputStream(Math.max(0, Math.min(limit, 8192)));
        int at = 0;
        while (at < value.length()) {
            int point = Character.codePointAt(value, at);
            // A lone surrogate has no UTF-8: it is written as '?', here
            // rather than by the encoder's own replacement. A valid pair
            // comes through as one code point above them.
            byte[] encoded =
                    point >= 0xD800 && point <= 0xDFFF
                            ? new byte[] {'?'}
                            : new String(Character.toChars(point)).getBytes(StandardCharsets.UTF_8);
            if (out.size() + encoded.length > limit) {
                break;
            }
            out.write(encoded, 0, encoded.length);
            at += Character.charCount(point);
        }
        return out.toByteArray();
    }

    /** Asks for the accelerometer and gyroscope readings, or stops them. */
    void sensors(int on) {
        synchronized (lock) {
            wanted = on != 0;
            apply();
        }
    }

    /** The activity paused ({@code true}) or resumed ({@code false}). */
    void paused(boolean value) {
        synchronized (lock) {
            paused = value;
            apply();
        }
    }

    /**
     * Makes the listener match what is wanted while not paused. A failed
     * registration unregisters whatever did register and leaves
     * {@code listening} false, so asking again retries. Caller holds
     * {@code lock} (as does {@link #stop} and the lazy manager setup).
     */
    private void apply() {
        if (!wanted || paused) {
            stop();
            return;
        }
        if (listening) {
            return;
        }
        try {
            SensorManager manager = sensors();
            if (manager == null) {
                return;
            }
            Handler main = new Handler(Looper.getMainLooper());
            boolean any = false;
            if (accelerometer != null) {
                any = true;
                if (!manager.registerListener(
                        this, accelerometer, SensorManager.SENSOR_DELAY_GAME, main)) {
                    stop();
                    return;
                }
            }
            if (gyroscope != null) {
                any = true;
                if (!manager.registerListener(
                        this, gyroscope, SensorManager.SENSOR_DELAY_GAME, main)) {
                    stop();
                    return;
                }
            }
            listening = any;
        } catch (RuntimeException ignored) {
            stop();
        }
    }

    private void stop() {
        if (!listening) {
            // A half-finished registration may still hold the listener.
            SensorManager manager = sensors;
            if (manager != null) {
                try {
                    manager.unregisterListener(this);
                } catch (RuntimeException ignored) {
                    // Already gone, or never there: nothing to undo.
                }
            }
            return;
        }
        listening = false;
        try {
            SensorManager manager = sensors();
            if (manager != null) {
                manager.unregisterListener(this);
            }
        } catch (RuntimeException ignored) {
            // Already unregistered: nothing to undo.
        }
    }

    /** Stops the sensors, once the program is over. */
    void release() {
        sensors(0);
    }

    @Override
    public void onSensorChanged(SensorEvent event) {
        float[] values = event.values;
        if (values.length < 3) {
            return;
        }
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
