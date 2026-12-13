package org.flos.phirapro;

import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.util.Log;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.UUID;

/** 把外部 Uri 转成 Rust 可读的本地路径：总是复制进应用缓存目录。 */
final class UriFiles {

    private static final String TAG = "PhiraPro";
    private static final String PREFIX = "phira-import-";
    private static final long STALE_MS = 24L * 60 * 60 * 1000;

    private UriFiles() {}

    static Uri fromIntent(Intent intent) {
        if (intent == null) return null;
        Uri uri = intent.getData();
        if (isFileUri(uri)) return uri;
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            // The sender may supply the stream in either the extra or ClipData.
            Object stream = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (stream instanceof Uri && isFileUri((Uri) stream)) return (Uri) stream;
        }
        ClipData clip = intent.getClipData();
        if (clip != null) {
            for (int i = 0; i < clip.getItemCount(); i++) {
                uri = clip.getItemAt(i).getUri();
                if (isFileUri(uri)) return uri;
            }
        }
        return null;
    }

    private static boolean isFileUri(Uri uri) {
        return uri != null && ("file".equals(uri.getScheme()) || "content".equals(uri.getScheme()));
    }

    /**
     * Copy the referenced file into the app cache and return that path.
     *
     * Rust opens the returned path directly, so it must never point at external
     * storage: on Android 7+ that requires a runtime permission the game does
     * not hold for "open with" intents. Copying also keeps the source stable
     * while the import runs.
     */
    static String materialize(Context context, Uri uri) {
        File out = null;
        try {
            try (InputStream in = open(context, uri)) {
                if (in == null) return null;
                out = new File(context.getCacheDir(), PREFIX + UUID.randomUUID() + suffix(context, uri));
                byte[] buffer = new byte[64 * 1024];
                try (OutputStream os = new FileOutputStream(out)) {
                    int n;
                    while ((n = in.read(buffer)) != -1) {
                        os.write(buffer, 0, n);
                    }
                }
            }
            cleanup(context);
            return out.getAbsolutePath();
        } catch (Exception e) {
            if (out != null) out.delete();
            Log.w(TAG, "Could not copy import: " + e.getClass().getSimpleName());
            return null;
        }
    }

    private static InputStream open(Context context, Uri uri) throws Exception {
        if ("file".equals(uri.getScheme())) {
            String path = uri.getPath();
            if (path == null) {
                return null;
            }
            return new FileInputStream(path);
        }
        return context.getContentResolver().openInputStream(uri);
    }

    /** Keep the source extension so the importer and logs stay recognizable. */
    private static String suffix(Context context, Uri uri) {
        String name = uri.getLastPathSegment();
        if ("content".equals(uri.getScheme())) {
            try (Cursor cursor = context.getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) name = cursor.getString(0);
            } catch (RuntimeException ignored) {
                // Some providers support opening a stream without exposing a display name.
            }
        }
        if (name == null) {
            return "";
        }
        int dot = name.lastIndexOf('.');
        if (dot < 0 || dot == name.length() - 1) {
            return "";
        }
        String suffix = name.substring(dot);
        return suffix.matches("\\.[a-zA-Z0-9]{1,15}") ? suffix : "";
    }

    private static void cleanup(Context context) {
        File dir = context.getCacheDir();
        File[] files = dir.listFiles();
        if (files == null) {
            return;
        }
        long now = System.currentTimeMillis();
        for (File file : files) {
            if (file.getName().startsWith(PREFIX) && now - file.lastModified() > STALE_MS) {
                if (!file.delete()) {
                    Log.w(TAG, "failed to remove stale import " + file);
                }
            }
        }
    }
}
