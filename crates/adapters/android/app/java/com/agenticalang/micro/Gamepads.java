package com.agenticalang.micro;

import android.app.Activity;
import android.content.Context;
import android.hardware.input.InputManager;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/**
 * Passes what the game controllers do to the VM (`src/gamepad.rs`). Their keys go on to the views and the system only
 * while widgets are on the screen, where they move the focus, press and go back.
 */
final class Gamepads implements InputManager.InputDeviceListener {
    private final Activity activity;
    private final View screen;
    private final Widgets widgets;
    private final InputManager manager;
    private boolean connected;

    Gamepads(Activity activity, View screen, Widgets widgets) {
        this.activity = activity;
        this.screen = screen;
        this.widgets = widgets;
        manager = (InputManager) activity.getSystemService(Context.INPUT_SERVICE);
    }

    void resume() {
        manager.registerInputDeviceListener(this, null);
        connect();
    }

    void pause() {
        manager.unregisterInputDeviceListener(this);
    }

    /**
     * Android calls so what has the buttons of a controller and axes too. Some fingerprint readers
     * say that they are a gamepad, but have no axes.
     */
    private static boolean controller(InputDevice device) {
        return device != null && device.supportsSource(InputDevice.SOURCE_JOYSTICK);
    }

    private void connect() {
        int[] all = InputDevice.getDeviceIds();
        ByteBuffer found = ByteBuffer.allocateDirect(all.length * 4).order(ByteOrder.nativeOrder());
        for (int id : all) {
            if (controller(InputDevice.getDevice(id))) {
                found.putInt(id);
            }
        }
        int count = found.position() / 4;
        Native.pads(found, count);
        connected = count > 0;
        focus();
    }

    /** The widgets gave way to shapes: what was pressed on them is not for the program that draws. */
    void shapes() {
        Native.padsLetGo();
        focus();
    }

    /** With no view in focus, Android keeps the first press of an arrow to choose one. */
    private void focus() {
        if (connected && !widgets.shown() && activity.getCurrentFocus() == null) {
            screen.requestFocus();
        }
    }

    /** Whether nobody else hears the key: Android makes Back or a click of a button that nobody takes. */
    boolean key(KeyEvent event) {
        return heard(event) && !widgets.shown();
    }

    private static boolean heard(KeyEvent event) {
        int code = event.getKeyCode();
        InputDevice device = event.getDevice();
        if (!controller(device)) {
            return KeyEvent.isGamepadButton(code);
        }
        // Android made it of a button or a stick, which the VM heard already.
        if ((event.getFlags() & KeyEvent.FLAG_FALLBACK) != 0) {
            return true;
        }
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN;
        if (Native.padKey(event.getDeviceId(), code, down, event.getRepeatCount() > 0)
                || KeyEvent.isGamepadButton(code)) {
            return true;
        }
        // The volume, or the letters of a keyboard on the controller.
        return !event.isSystem() && device.getKeyboardType() != InputDevice.KEYBOARD_TYPE_ALPHABETIC;
    }

    /**
     * The views always hear the move too: Android makes arrows of it, which `key` takes, and repeats them until it sees
     * the stick at rest.
     */
    void moved(MotionEvent event) {
        if (!event.isFromSource(InputDevice.SOURCE_JOYSTICK)) {
            return;
        }
        InputDevice device = event.getDevice();
        boolean triggers = has(device, MotionEvent.AXIS_LTRIGGER)
                || has(device, MotionEvent.AXIS_RTRIGGER)
                || has(device, MotionEvent.AXIS_BRAKE)
                || has(device, MotionEvent.AXIS_GAS);
        boolean rxRy = has(device, MotionEvent.AXIS_RX) && has(device, MotionEvent.AXIS_RY);
        // One event has all the moves since the last frame: an arrow may come and go in them.
        for (int i = 0; i < event.getHistorySize(); i++) {
            int at = i;
            send(event, axis -> event.getHistoricalAxisValue(axis, at), triggers, rxRy);
        }
        send(event, event::getAxisValue, triggers, rxRy);
    }

    private static boolean has(InputDevice device, int axis) {
        return device != null && device.getMotionRange(axis) != null;
    }

    private interface Axes {
        float value(int axis);
    }

    private static void send(MotionEvent event, Axes axes, boolean triggers, boolean rxRy) {
        Native.padMoved(
                event.getDeviceId(),
                axes.value(MotionEvent.AXIS_X),
                axes.value(MotionEvent.AXIS_Y),
                axes.value(MotionEvent.AXIS_Z),
                axes.value(MotionEvent.AXIS_RZ),
                axes.value(MotionEvent.AXIS_RX),
                axes.value(MotionEvent.AXIS_RY),
                axes.value(MotionEvent.AXIS_LTRIGGER),
                axes.value(MotionEvent.AXIS_RTRIGGER),
                axes.value(MotionEvent.AXIS_BRAKE),
                axes.value(MotionEvent.AXIS_GAS),
                axes.value(MotionEvent.AXIS_HAT_X),
                axes.value(MotionEvent.AXIS_HAT_Y),
                triggers,
                rxRy);
    }

    @Override
    public void onInputDeviceAdded(int id) {
        connect();
    }

    @Override
    public void onInputDeviceRemoved(int id) {
        connect();
    }

    @Override
    public void onInputDeviceChanged(int id) {
        connect();
    }
}
