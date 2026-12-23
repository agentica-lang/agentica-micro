package com.agenticalang.micro;

import android.content.res.AssetFileDescriptor;
import android.content.res.AssetManager;
import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;
import java.io.IOException;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * The music of {@code Sound}: one bundled track, read from its file as it
 * plays. A {@link MediaPlayer} wants one thread with a looper, so each
 * call only posts to {@code thread}, which owns every field below it.
 *
 * <p>A repeated track is a chain of players, each set as the next of the
 * one before. {@code setLooping} is not used: at the end of the file it
 * plays out and stops the audio track, and only then seeks to the start,
 * which is heard as a gap. A next player takes over the audio track while
 * it still sounds.
 */
final class Music {
    /** As in boards/android/sound.agc. */
    static final int MAX_BYTES = 8 << 20;

    private final AssetManager assets;
    private final HandlerThread thread = new HandlerThread("music");
    private final Handler handler;
    /** The newest play or stop: a start that is not this one any more does nothing. */
    private final AtomicInteger latest = new AtomicInteger();

    private MediaPlayer current;
    /** Ready to follow {@code current}; null when the track plays once. */
    private MediaPlayer next;
    private String name;
    private float volume;
    private boolean paused;
    private boolean hidden;

    Music(AssetManager assets) {
        this.assets = assets;
        thread.start();
        handler = new Handler(thread.getLooper());
    }

    /** 0 when the track was asked for, or why it cannot be. */
    int play(String name, float volume, boolean repeat) {
        try (AssetFileDescriptor file = assets.openFd(name)) {
            if (file.getLength() > MAX_BYTES) {
                return Sound.TOO_BIG;
            }
        } catch (IOException failure) {
            return Sound.NOT_THERE;
        }
        int request = latest.incrementAndGet();
        return post(() -> start(request, name, volume, repeat)) ? 0 : Sound.FAILED;
    }

    void volume(float volume) {
        post(
                () -> {
                    this.volume = volume;
                    if (current != null) {
                        current.setVolume(volume, volume);
                    }
                    if (next != null) {
                        next.setVolume(volume, volume);
                    }
                });
    }

    void pause(boolean paused) {
        post(
                () -> {
                    this.paused = paused;
                    sound();
                });
    }

    /** The app went to the background, or came back. */
    void hide(boolean hidden) {
        post(
                () -> {
                    this.hidden = hidden;
                    sound();
                });
    }

    void stop() {
        latest.incrementAndGet();
        post(this::clear);
    }

    void release() {
        stop();
        thread.quitSafely();
    }

    /** Runs {@code step} on the music's thread; what goes wrong there ends the music, not the app. */
    private boolean post(Runnable step) {
        return handler.post(
                () -> {
                    try {
                        step.run();
                    } catch (RuntimeException failure) {
                        fail(failure.toString());
                    }
                });
    }

    private void start(int request, String name, float volume, boolean repeat) {
        if (request != latest.get()) {
            return;
        }
        clear();
        this.name = name;
        this.volume = volume;
        paused = false;
        try {
            current = open();
            sound();
            if (repeat) {
                follow();
            }
        } catch (IOException | RuntimeException failure) {
            fail(failure.toString());
        }
    }

    /**
     * A player of the track, ready to start. Each opens the asset again:
     * players that share a descriptor would move each other's place in it.
     */
    private MediaPlayer open() throws IOException {
        MediaPlayer player = new MediaPlayer();
        try (AssetFileDescriptor file = assets.openFd(name)) {
            player.setAudioAttributes(
                    new AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_GAME)
                            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                            .build());
            player.setDataSource(file);
            player.setVolume(volume, volume);
            player.setOnCompletionListener(this::ended);
            player.setOnErrorListener(
                    (failed, what, extra) -> {
                        if (failed == current || failed == next) {
                            fail("error " + what + " " + extra);
                        }
                        return true;
                    });
            player.prepare();
            return player;
        } catch (IOException | RuntimeException failure) {
            player.release();
            throw failure;
        }
    }

    private void follow() throws IOException {
        next = open();
        current.setNextMediaPlayer(next);
    }

    private void ended(MediaPlayer player) {
        if (player != current) {
            return;
        }
        if (next == null) {
            clear();
            return;
        }
        current = next;
        next = null;
        player.release();
        try {
            sound();
            follow();
        } catch (IOException | RuntimeException failure) {
            fail(failure.toString());
        }
    }

    /**
     * Makes {@code current} sound or not, as the program and the app ask.
     * A player that started as the next of another does not know that it
     * plays, and refuses a pause until it is told to start.
     */
    private void sound() {
        if (current == null) {
            return;
        }
        if (!paused && !hidden) {
            current.start();
        } else if (current.isPlaying()) {
            current.start();
            current.pause();
        }
    }

    private void fail(String why) {
        Log.e("agentica", "music " + name + ": " + why);
        clear();
    }

    private void clear() {
        if (current != null) {
            current.release();
            current = null;
        }
        if (next != null) {
            next.release();
            next = null;
        }
    }
}
