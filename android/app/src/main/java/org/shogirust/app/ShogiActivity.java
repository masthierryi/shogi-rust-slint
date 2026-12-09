package org.shogirust.app;

import android.app.Activity;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;

public final class ShogiActivity extends NativeActivity {
    private static final int BACKDROP_REQUEST = 21;
    private static final long BACKDROP_LIMIT = 20L * 1024 * 1024;

    private static native void backdropSelected(String path, int status);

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
        new Thread(() -> copyBackdrop(uri), "shogi-backdrop-picker").start();
    }

    private void copyBackdrop(Uri uri) {
        File selected = null;
        try {
            selected = File.createTempFile("backdrop-selection-", ".image", getCacheDir());
            try (InputStream input = getContentResolver().openInputStream(uri);
                 FileOutputStream output = new FileOutputStream(selected)) {
                if (input == null) throw new IOException("Cannot open image");
                byte[] buffer = new byte[8192];
                long total = 0;
                for (int count; (count = input.read(buffer)) != -1;) {
                    total += count;
                    if (total > BACKDROP_LIMIT) throw new IOException("Image exceeds import limit");
                    output.write(buffer, 0, count);
                }
            }
            backdropSelected(selected.getAbsolutePath(), 1);
        } catch (IOException | SecurityException error) {
            if (selected != null) selected.delete();
            backdropSelected(null, 2);
        }
    }
}
