package org.openxiii;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;
import android.util.Log;

import androidx.core.app.NotificationCompat;
import androidx.core.app.ServiceCompat;
import androidx.core.content.ContextCompat;

/**
 * Keeps the game's process alive while the player is on the phone's home screen or in another
 * app. Without it, Android sees the backgrounded game as a cached process and, short of memory,
 * kills it: coming back restarted the game and the current game was lost. A foreground service
 * in the game's process (":game", the same as GameActivityXiii) keeps it out of that list. It
 * runs only while the game is in the background (GameActivityXiii.onStop until onResume), with a
 * silent notification that brings the game back when tapped.
 */
public class GameKeepAlive extends Service {
    private static final String TAG = "OpenXIII";
    private static final String CHANNEL = "game-kept";
    private static final int NOTIFICATION_ID = 13;
    private static final String ACTION_START = "org.openxiii.KEEP_ALIVE_START";
    private static final String ACTION_STOP = "org.openxiii.KEEP_ALIVE_STOP";

    /** Called by the game activity when it leaves the screen. Never throws: a refusal by the
     * system only means the process may be killed as before. Returns whether it was started. */
    static boolean start(Context context) {
        try {
            Intent i = new Intent(context, GameKeepAlive.class).setAction(ACTION_START);
            ContextCompat.startForegroundService(context, i);
            return true;
        } catch (RuntimeException e) {
            Log.w(TAG, "keep-alive: not started: " + e);
            return false;
        }
    }

    /** Called by the game activity back on the screen or ending. Delivered as a command rather
     * than stopService, so that the service has always called startForeground before it stops
     * (stopping it in between ends the process on some Android versions). */
    static void stop(Context context) {
        try {
            context.startService(new Intent(context, GameKeepAlive.class).setAction(ACTION_STOP));
        } catch (RuntimeException e) {
            try {
                context.stopService(new Intent(context, GameKeepAlive.class));
            } catch (RuntimeException ignored) {
                // Nothing more to do: the service ends with the process.
            }
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE);
            stopSelf();
            return START_NOT_STICKY;
        }
        try {
            int type = Build.VERSION.SDK_INT >= 34 ? ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE : 0;
            ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(), type);
            Log.i(TAG, "keep-alive: game kept in memory in the background");
        } catch (RuntimeException e) {
            Log.w(TAG, "keep-alive: refused: " + e);
            stopSelf();
        }
        return START_NOT_STICKY;
    }

    private Notification notification() {
        if (Build.VERSION.SDK_INT >= 26) {
            NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm != null && nm.getNotificationChannel(CHANNEL) == null) {
                NotificationChannel c = new NotificationChannel(CHANNEL, getString(R.string.keep_alive_channel), NotificationManager.IMPORTANCE_LOW);
                c.setSound(null, null);
                c.enableVibration(false);
                c.setShowBadge(false);
                nm.createNotificationChannel(c);
            }
        }
        Intent back = new Intent(this, GameActivityXiii.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        PendingIntent tap = PendingIntent.getActivity(this, 0, back,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        return new NotificationCompat.Builder(this, CHANNEL)
                .setSmallIcon(R.mipmap.ic_launcher_monochrome)
                .setContentTitle(getString(R.string.app_name))
                .setContentText(getString(R.string.keep_alive_text))
                .setContentIntent(tap)
                .setOngoing(true)
                .setSilent(true)
                .setShowWhen(false)
                .setPriority(NotificationCompat.PRIORITY_LOW)
                .setCategory(NotificationCompat.CATEGORY_SERVICE)
                .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
                .build();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
