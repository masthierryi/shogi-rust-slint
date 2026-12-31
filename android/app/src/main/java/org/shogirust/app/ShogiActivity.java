package org.shogirust.app;

import android.app.Activity;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.window.OnBackInvokedDispatcher;
import android.window.OnBackInvokedCallback;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.util.AtomicFile;
import android.util.Log;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.FileInputStream;
import android.media.MediaPlayer;

public final class ShogiActivity extends NativeActivity {
    static {
        // NativeActivity loads ANativeActivity_onCreate separately from ART's JNI lookup.
        System.loadLibrary("shogi_app");
    }
    private static final int BACKDROP_REQUEST = 21;
    private static final int IMPORT_REQUEST = 22;
    private static final int EXPORT_REQUEST = 23;
    private static final long MAX_BACKUP_BYTES = 100L * 1024 * 1024;
    private MediaPlayer movePlayer;
    private static final int MAX_BACKDROP_EDGE = 1280;
    private OnBackInvokedCallback backCallback;

    private static native void backdropSelected(String path, int status);

    private static native void backRequested();

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (Build.VERSION.SDK_INT >= 33) {
            backCallback = ShogiActivity::backRequested;
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, backCallback);
        }
    }

    @Override
    protected void onDestroy() {
        if (Build.VERSION.SDK_INT >= 33 && backCallback != null) {
            getOnBackInvokedDispatcher().unregisterOnBackInvokedCallback(backCallback);
        }
        if (movePlayer != null) {
            movePlayer.release();
            movePlayer = null;
        }
        super.onDestroy();
    }

    public void setKeepScreenOn(boolean enabled) {
        runOnUiThread(() -> {
            if (enabled) getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else getWindow().clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        });
    }

    public void playMoveSound(int preset, float volume) {
        runOnUiThread(() -> {
            if (isDestroyed() || isFinishing()) return;
            try {
                if (movePlayer != null) movePlayer.release();
                MediaPlayer player = new MediaPlayer();
                movePlayer = player;
                player.setDataSource(new File(getFilesDir(), "move-sound-" + preset + ".mp3").getAbsolutePath());
                player.setOnPreparedListener(ready -> {
                    if (movePlayer == ready) {
                        try { ready.setVolume(volume, volume); ready.start(); } catch (RuntimeException ignored) { }
                    }
                });
                player.setOnCompletionListener(this::releaseMoveSound);
                player.setOnErrorListener((failed, what, extra) -> {
                    releaseMoveSound(failed);
                    return true;
                });
                player.prepareAsync();
            } catch (IOException | RuntimeException ignored) {
                if (movePlayer != null) releaseMoveSound(movePlayer);
            }
        });
    }

    private void releaseMoveSound(MediaPlayer player) {
        if (movePlayer == player) {
            movePlayer = null;
            player.release();
        }
    }

    public void importBackup() {
        chooseBackup(Intent.ACTION_OPEN_DOCUMENT, IMPORT_REQUEST);
    }

    public void exportBackup() {
        chooseBackup(Intent.ACTION_CREATE_DOCUMENT, EXPORT_REQUEST);
    }

    private void chooseBackup(String action, int request) {
        runOnUiThread(() -> {
            Intent intent = new Intent(action);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType(request == EXPORT_REQUEST ? "application/json" : "*/*");
            if (request == EXPORT_REQUEST) intent.putExtra(Intent.EXTRA_TITLE, "shogi-save.json");
            try {
                startActivityForResult(intent, request);
            } catch (ActivityNotFoundException | SecurityException error) {
                backdropSelected(null, 2);
            }
        });
    }

    @Override
    public void onBackPressed() {
        backRequested();
    }

    public void minimizeFromRust() {
        runOnUiThread(() -> {
            if (!isFinishing() && !isDestroyed()) moveTaskToBack(true);
        });
    }

    public void chooseBackdrop() {
        runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("image/*");
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            try {
                startActivityForResult(intent, BACKDROP_REQUEST);
            } catch (RuntimeException error) {
                Log.w("ShogiBackdrop", "Could not open the image picker", error);
                backdropSelected(null, 2);
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == IMPORT_REQUEST || request == EXPORT_REQUEST) {
            Uri document = data == null ? null : data.getData();
            if (result != Activity.RESULT_OK || document == null) {
                backdropSelected(null, 0);
            } else {
                new Thread(() -> transferBackup(document, request), "shogi-backup-picker").start();
            }
            return;
        }
        if (request != BACKDROP_REQUEST) return;
        Uri uri = data == null ? null : data.getData();
        if (result != Activity.RESULT_OK || uri == null) {
            backdropSelected(null, 0);
            return;
        }
        new Thread(() -> importBackdrop(uri), "shogi-backdrop-picker").start();
    }

    private void transferBackup(Uri document, int request) {
        File local = new File(getFilesDir(), request == IMPORT_REQUEST ? "backup-import.tmp" : "backup-export.tmp");
        try (InputStream input = request == IMPORT_REQUEST
                ? getContentResolver().openInputStream(document) : new FileInputStream(local);
             OutputStream output = request == IMPORT_REQUEST
                ? new FileOutputStream(local) : getContentResolver().openOutputStream(document, "wt")) {
            if (input == null || output == null) throw new IOException("Cannot open backup document");
            byte[] buffer = new byte[16384];
            long total = 0;
            int count;
            while ((count = input.read(buffer)) != -1) {
                total += count;
                if (total > MAX_BACKUP_BYTES) throw new IOException("Backup exceeds the size limit");
                output.write(buffer, 0, count);
            }
            output.flush();
        } catch (IOException | RuntimeException error) {
            if (request == IMPORT_REQUEST) local.delete();
            backdropSelected(null, 2);
            return;
        }
        backdropSelected(local.getAbsolutePath(), 1);
    }

    private void importBackdrop(Uri uri) {
        Bitmap bitmap = null;
        try {
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            try (InputStream input = openImage(uri)) {
                BitmapFactory.decodeStream(input, null, options);
            }
            int largestEdge = Math.max(options.outWidth, options.outHeight);
            if (options.outWidth <= 0 || options.outHeight <= 0) {
                throw new IOException("Cannot read image dimensions");
            }
            options.inJustDecodeBounds = false;
            options.inPreferredConfig = Bitmap.Config.ARGB_8888;
            options.inSampleSize = 1;
            while ((largestEdge + (long) options.inSampleSize - 1)
                    / options.inSampleSize > MAX_BACKDROP_EDGE) {
                options.inSampleSize *= 2;
            }
            try (InputStream input = openImage(uri)) {
                bitmap = BitmapFactory.decodeStream(input, null, options);
            }
            if (bitmap == null) throw new IOException("Cannot decode image");
            int decodedEdge = Math.max(bitmap.getWidth(), bitmap.getHeight());
            if (decodedEdge > MAX_BACKDROP_EDGE) {
                Bitmap scaled = Bitmap.createScaledBitmap(bitmap,
                        Math.max(1, bitmap.getWidth() * MAX_BACKDROP_EDGE / decodedEdge),
                        Math.max(1, bitmap.getHeight() * MAX_BACKDROP_EDGE / decodedEdge), true);
                bitmap.recycle();
                bitmap = scaled;
            }

            File selected = new File(getFilesDir(), "custom_background.png");
            AtomicFile destination = new AtomicFile(selected);
            FileOutputStream output = destination.startWrite();
            boolean committed = false;
            try {
                if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, output)) {
                    throw new IOException("Cannot encode image");
                }
                destination.finishWrite(output);
                committed = true;
            } finally {
                if (!committed) destination.failWrite(output);
            }
            bitmap.recycle();
            bitmap = null;
            if (!selected.isFile() || selected.length() == 0) throw new IOException("Image was not saved");
            reportBackdrop(selected.getAbsolutePath(), 1);
        } catch (IOException | RuntimeException | OutOfMemoryError error) {
            Log.w("ShogiBackdrop", "Could not import background image", error);
            reportBackdrop(null, 2);
        } finally {
            if (bitmap != null) bitmap.recycle();
        }
    }

    private InputStream openImage(Uri uri) throws IOException {
        InputStream input = getContentResolver().openInputStream(uri);
        if (input == null) throw new IOException("Cannot open image");
        return input;
    }

    private void reportBackdrop(String path, int status) {
        runOnUiThread(() -> {
            if (!isDestroyed() && !isFinishing()) backdropSelected(path, status);
        });
    }
}
