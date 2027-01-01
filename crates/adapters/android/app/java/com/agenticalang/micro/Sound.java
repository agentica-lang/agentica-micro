package com.agenticalang.micro;

import android.content.Context;
import android.content.res.AssetFileDescriptor;
import android.media.AudioAttributes;
import android.media.MediaMetadataRetriever;
import android.media.SoundPool;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/**
 * The Java side of the {@code Sound} host module ({@code boards/android/sound.agc},
 * {@code sound.rs} of micro-hosted): a {@link SoundPool} over the bundled assets, with
 * the limits {@code refusal} enforces before a clip loads: at most 1 MiB
 * and 10 seconds. Loading waits for the pool to decode the clip, so a
 * play right after it sounds. Failures are negative answers, never an
 * exception across JNI. The activity pauses the app through
 * {@link #setPaused(boolean)}: every stream pauses with it and resumes
 * when the activity does, as the web pages do. The music is a
 * {@link Music}, which never makes a caller wait.
 *
 * <p>The pool, the waiter and the released flag are guarded by {@code lock}.
 * A load holds it only to start the decode and to take the answer: the
 * wait for the decode happens outside it, so a play, a stop or the app
 * pausing is never held up by a clip that is loading. A load answer for
 * any sound but the one being loaded is ignored. Loads come from
 * the VM thread one at a time, so one waiter is enough.
 */
final class Sound {
    // The limits of boards/android/sound.agc, as in sound.rs of micro-hosted.
    static final int MAX_NAME = 256;
    static final int MAX_BYTES = 1 << 20;
    static final int MAX_MS = 10_000;
    static final int MAX_STREAMS = 8;

    static final int NOT_THERE = -1;
    static final int TOO_BIG = -2;
    static final int FAILED = -3;
    private static final int TOO_LONG = -4;
    private static final int NOT_SOUND = -5;

    /** How long a load waits for the pool to decode its clip. */
    private static final long LOAD_MS = 5_000;

    private final Object lock = new Object();
    private final SoundPool pool;
    private final Context assets;
    private final Music music;
    private boolean released;
    private Waiter waiter;

    /** One load the pool has not answered yet. */
    static final class Waiter {
        final CountDownLatch latch = new CountDownLatch(1);
        /**
         * The sound this load waits for: set under {@code lock} right
         * after the pool takes the load, before the lock is let go, so
         * a callback that fires at once waits for it. Guarded by
         * {@code lock}.
         */
        int expectedId = -1;
        volatile int status = -1;

        /**
         * The pool's answer for {@code soundId}, called with {@code lock}
         * held. Only the awaited sound counts: an answer for any other
         * id (a stale load's) is ignored and wakes nobody.
         */
        boolean accept(int soundId, int answerStatus) {
            if (expectedId <= 0 || soundId != expectedId) {
                return false;
            }
            status = answerStatus;
            latch.countDown();
            return true;
        }
    }

    Sound(Context context) {
        assets = context == null ? null : context.getApplicationContext();
        music = assets == null ? null : new Music(assets.getAssets());
        // A null context (a host-side check) makes no pool: every call
        // then answers FAILED, as Store does without one.
        pool =
                assets == null
                        ? null
                        : new SoundPool.Builder()
                                .setMaxStreams(MAX_STREAMS)
                                .setAudioAttributes(
                                        new AudioAttributes.Builder()
                                                .setUsage(AudioAttributes.USAGE_GAME)
                                                .setContentType(
                                                        AudioAttributes.CONTENT_TYPE_SONIFICATION)
                                                .build())
                                .build();
        if (pool != null) {
            pool.setOnLoadCompleteListener(
                    (pool, soundId, status) -> {
                        synchronized (lock) {
                            Waiter waiting = waiter;
                            if (waiting != null) {
                                waiting.accept(soundId, status);
                            }
                        }
                    });
        }
    }

    /**
     * The name in {@code in} (a little-endian length, then its bytes, as
     * {@code jni.rs} writes it) loaded as a clip: the pool's sound id, or
     * {@link #NOT_THERE}, {@link #TOO_BIG}, {@link #TOO_LONG},
     * {@link #NOT_SOUND} or {@link #FAILED}.
     */
    int load(ByteBuffer in) {
        String name = decode(in);
        if (name == null || assets == null) {
            return FAILED;
        }
        AssetFileDescriptor file;
        try {
            file = assets.getAssets().openFd(name);
        } catch (IOException failure) {
            return NOT_THERE;
        } catch (RuntimeException failure) {
            return FAILED;
        }
        MediaMetadataRetriever meta = null;
        try {
            long bytes = file.getLength();
            long duration = -1;
            if (bytes > 0 && bytes <= MAX_BYTES) {
                try {
                    meta = new MediaMetadataRetriever();
                    meta.setDataSource(
                            file.getFileDescriptor(), file.getStartOffset(), bytes);
                    duration = durationOf(meta);
                } catch (RuntimeException failure) {
                    duration = -1;
                }
            }
            int refuse = refusal(bytes, duration);
            if (refuse != 0) {
                return refuse;
            }
            Waiter waiting = new Waiter();
            int id;
            synchronized (lock) {
                if (released || pool == null) {
                    return FAILED;
                }
                waiter = waiting;
                try {
                    id = pool.load(file, 1);
                } catch (RuntimeException failure) {
                    waiter = null;
                    return NOT_SOUND;
                }
                // Still under the lock the listener takes: a callback
                // that already fired waits for this assignment, then
                // matches (or is ignored as stale) against it.
                waiting.expectedId = id;
            }
            if (id <= 0) {
                synchronized (lock) {
                    if (waiter == waiting) {
                        waiter = null;
                    }
                }
                return NOT_SOUND;
            }
            // The wait is outside the lock: the pool's answer takes it
            // only to record itself, and plays and pauses go on.
            boolean decoded;
            try {
                decoded = waiting.latch.await(LOAD_MS, TimeUnit.MILLISECONDS);
            } catch (InterruptedException failure) {
                Thread.currentThread().interrupt();
                decoded = false;
            } finally {
                synchronized (lock) {
                    if (waiter == waiting) {
                        waiter = null;
                    }
                }
            }
            if (!decoded || waiting.status != 0) {
                unload(id);
                return NOT_SOUND;
            }
            return id;
        } finally {
            if (meta != null) {
                try {
                    meta.release();
                } catch (IOException failure) {
                    // Nothing is read from it any more.
                }
            }
            try {
                file.close();
            } catch (IOException failure) {
                // The pool has its copy or the load already failed.
            }
        }
    }

    /** Plays a loaded clip once, as a stream id; 0 when it did not start. */
    int play(int soundId, float volume, float rate) {
        synchronized (lock) {
            if (released || pool == null) {
                return 0;
            }
            try {
                return pool.play(soundId, volume, volume, 1, 0, rate);
            } catch (RuntimeException failure) {
                return 0;
            }
        }
    }

    /** Stops one stream; a stream that already ended is not an error. */
    void stop(int streamId) {
        synchronized (lock) {
            if (!released && pool != null) {
                try {
                    pool.stop(streamId);
                } catch (RuntimeException failure) {
                    // Nothing was playing under that id.
                }
            }
        }
    }

    /** Unloads a clip the program dropped. */
    void unload(int soundId) {
        synchronized (lock) {
            if (!released && pool != null) {
                try {
                    pool.unload(soundId);
                } catch (RuntimeException failure) {
                    // The clip was already gone.
                }
            }
        }
    }

    /** Asks for the track named in {@code in}, as {@link #load} reads it: 0 or a failure. */
    int playMusic(ByteBuffer in, float volume, int repeat) {
        String name = decode(in);
        return name == null || music == null ? FAILED : music.play(name, volume, repeat != 0);
    }

    void musicVolume(float volume) {
        if (music != null) {
            music.volume(volume);
        }
    }

    void pauseMusic(int paused) {
        if (music != null) {
            music.pause(paused != 0);
        }
    }

    void stopMusic() {
        if (music != null) {
            music.stop();
        }
    }

    /** Releases the pool and the music, once the program is over. */
    void release() {
        if (music != null) {
            music.release();
        }
        synchronized (lock) {
            released = true;
            waiter = null;
            if (pool != null) {
                try {
                    pool.release();
                } catch (RuntimeException failure) {
                    // Already released.
                }
            }
        }
    }

    /** Pauses every stream and the music with the app, or resumes them with it. */
    void setPaused(boolean paused) {
        synchronized (lock) {
            if (!released && pool != null) {
                music.hide(paused);
                try {
                    if (paused) {
                        pool.autoPause();
                    } else {
                        pool.autoResume();
                    }
                } catch (RuntimeException failure) {
                    // The pool is going away.
                }
            }
        }
    }

    /** The duration {@code meta} reads, or -1 when it has none that parses. */
    private static long durationOf(MediaMetadataRetriever meta) {
        String text = meta.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION);
        if (text == null) {
            return -1;
        }
        try {
            return Long.parseLong(text);
        } catch (NumberFormatException failure) {
            return -1;
        }
    }

    /**
     * Why a clip of {@code bytes} bytes and {@code durationMs}
     * milliseconds must be refused: {@link #TOO_BIG} past the byte cap,
     * {@link #TOO_LONG} past the duration cap, {@link #NOT_SOUND} when
     * either is unknown, or 0 when the clip may load.
     */
    static int refusal(long bytes, long durationMs) {
        if (bytes > MAX_BYTES) {
            return TOO_BIG;
        }
        if (bytes <= 0 || durationMs < 0) {
            return NOT_SOUND;
        }
        if (durationMs > MAX_MS) {
            return TOO_LONG;
        }
        return 0;
    }

    /**
     * The name {@code in} holds: a little-endian length (as {@code jni.rs}
     * writes it), then the name's bytes. Null when the prefix is malformed
     * or the name is past {@link #MAX_NAME}. A buffer reads big-endian by
     * default, so the order is set here, never inherited.
     */
    static String decode(ByteBuffer in) {
        if (in == null || in.remaining() < 4) {
            return null;
        }
        ByteBuffer view = in.duplicate();
        view.order(ByteOrder.LITTLE_ENDIAN);
        int nameLength = view.getInt();
        if (nameLength < 1 || nameLength > MAX_NAME || nameLength > view.remaining()) {
            return null;
        }
        byte[] nameBytes = new byte[nameLength];
        view.get(nameBytes);
        return new String(nameBytes, StandardCharsets.UTF_8);
    }
}
