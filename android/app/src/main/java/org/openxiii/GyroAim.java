package org.openxiii;

import android.content.Context;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.view.Surface;
import android.view.View;

/**
 * Aiming by moving the phone (Edit panel's option): the gyroscope's turns, around the screen's own
 * axes, sent to the game (NativeInput.gyro). The sensor is read only between start and stop.
 */
final class GyroAim implements SensorEventListener {
    /** A longer gap between two events (ns): the sensor paused, its turn is not known. */
    private static final long MAX_GAP_NS = 250_000_000L;

    /**
     * Time between two events (us), the shortest without the high sampling rate permission. Slower
     * than the frames (SENSOR_DELAY_GAME, 20 ms), the game's mouse smoothing fills the frames
     * without an event and the view turns too far: by 4 % at 60 frames a second, 17 % at 100.
     */
    private static final int PERIOD_US = 5000;

    private final View view;
    private final SensorManager manager;
    /** Null on a phone without a gyroscope. */
    private final Sensor sensor;
    private boolean running;
    private long last;
    private float speed = 1f;
    private final float[] turn = new float[2];

    GyroAim(View view) {
        this.view = view;
        manager = (SensorManager) view.getContext().getSystemService(Context.SENSOR_SERVICE);
        // Some phones only list the sensor that can wake them up, which is not the default one.
        Sensor found = manager == null ? null : manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE);
        if (found == null && manager != null) found = manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE, true);
        sensor = found;
        android.util.Log.i("OpenXIII", "gyroscope: " + (found == null ? "none" : found.getName()));
    }

    boolean available() {
        return sensor != null;
    }

    /** 1: the view turns by the phone's own angle. */
    void setSpeed(float speed) {
        this.speed = speed;
    }

    /** Starts or stops reading the sensor. */
    void run(boolean on) {
        on = on && sensor != null;
        if (on == running) return;
        if (on) {
            last = 0;
            running = manager.registerListener(this, sensor, PERIOD_US);
        } else {
            running = false;
            manager.unregisterListener(this);
        }
        android.util.Log.i("OpenXIII", "gyroscope aim " + (running ? "on" : "off"));
    }

    @Override
    public void onSensorChanged(SensorEvent e) {
        long gap = e.timestamp - last;
        boolean first = last == 0;
        last = e.timestamp;
        if (!running || first || gap <= 0 || gap > MAX_GAP_NS) return;
        int rotation = view.getDisplay() == null ? Surface.ROTATION_90 : view.getDisplay().getRotation();
        turn(rotation, e.values[0], e.values[1], gap * 1e-9f * speed, turn);
        NativeInput.gyro(turn[0], turn[1]);
    }

    @Override
    public void onAccuracyChanged(Sensor s, int accuracy) {}

    /**
     * The view's turn over dt seconds, in out: yaw to the right and pitch downwards (radians),
     * from the phone's angular speeds vx, vy (rad/s) around its own axes, for a screen turned by
     * rotation (Surface.ROTATION_*). A positive speed is counterclockwise seen from the axis's
     * end: around the screen's up axis the view goes left, around its right axis it goes up.
     */
    static void turn(int rotation, float vx, float vy, float dt, float[] out) {
        float x, y;
        switch (rotation) {
            case Surface.ROTATION_90: x = -vy; y = vx; break;
            case Surface.ROTATION_180: x = -vx; y = -vy; break;
            case Surface.ROTATION_270: x = vy; y = -vx; break;
            default: x = vx; y = vy; break;
        }
        out[0] = -y * dt;
        out[1] = -x * dt;
    }
}
