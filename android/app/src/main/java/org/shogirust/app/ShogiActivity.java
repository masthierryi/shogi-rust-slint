package org.shogirust.app;

import android.app.Activity;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.window.OnBackInvokedDispatcher;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.util.AtomicFile;
import android.util.Log;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;

public final class ShogiActivity extends NativeActivity {
    private static final int BACKDROP_REQUEST = 21;
    private static final int MAX_BACKDROP_EDGE = 1600;

    private static native void backdropSelected(String path, int status);

    private static native void backRequested();

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, ShogiActivity::backRequested);
        }
    }

    @Override
    public void onBackPressed() {
        backRequested();
    }

    public void finishFromRust() {
        runOnUiThread(this::finish);
    }

    public void chooseBackdrop() {
        runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("image/*");
            intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] { "image/png", "image/jpeg" });
            try {
                startActivityForResult(intent, BACKDROP_REQUEST);
            } catch (ActivityNotFoundException | SecurityException error) {
                backdropSelected(null, 2);
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != BACKDROP_REQUEST) return;
        Uri uri = data == null ? null : data.getData();
        if (result != Activity.RESULT_OK || uri == null) {
            backdropSelected(null, 0);
            return;
        }
        new Thread(() -> importBackdrop(uri), "shogi-backdrop-picker").start();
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
            backdropSelected(selected.getAbsolutePath(), 1);
        } catch (IOException | RuntimeException | OutOfMemoryError error) {
            Log.w("ShogiBackdrop", "Could not import background image", error);
            backdropSelected(null, 2);
        } finally {
            if (bitmap != null) bitmap.recycle();
        }
    }

    private InputStream openImage(Uri uri) throws IOException {
        InputStream input = getContentResolver().openInputStream(uri);
        if (input == null) throw new IOException("Cannot open image");
        return input;
    }
}
