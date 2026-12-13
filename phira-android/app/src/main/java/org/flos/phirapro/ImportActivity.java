package org.flos.phirapro;

import android.Manifest;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.widget.Toast;

import androidx.annotation.NonNull;
import androidx.appcompat.app.AppCompatActivity;

import java.io.File;

import quad_native.QuadNative;

/** 由系统「打开方式 → 导入到 Phira Pro」拉起（谱面包）。 */
public class ImportActivity extends AppCompatActivity {

    private static final String TAG = "PhiraPro";
    private static final int REQ_READ_STORAGE = 1101;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        Uri data = UriFiles.fromIntent(getIntent());
        if (data == null) {
            fail();
            return;
        }
        // A file:// URI outside the app sandbox is unreadable without the
        // legacy storage permission; ask for it once and retry after the user
        // answers instead of failing with EACCES inside the native importer.
        if (needsStoragePermission(data)) {
            if (savedInstanceState == null) {
                requestPermissions(new String[]{Manifest.permission.READ_EXTERNAL_STORAGE}, REQ_READ_STORAGE);
            }
            return;
        }
        importUri(data);
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, @NonNull String[] permissions, @NonNull int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode != REQ_READ_STORAGE) {
            return;
        }
        boolean granted = grantResults.length > 0 && grantResults[0] == PackageManager.PERMISSION_GRANTED;
        Uri data = UriFiles.fromIntent(getIntent());
        if (granted && data != null) {
            importUri(data);
        } else {
            fail();
        }
    }

    private boolean needsStoragePermission(Uri uri) {
        if (!"file".equals(uri.getScheme()) || Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Build.VERSION.SDK_INT > 32) {
            return false;
        }
        String path = uri.getPath();
        if (path == null) {
            return false;
        }
        if (new File(path).canRead()) {
            return false;
        }
        return checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED;
    }

    private void importUri(Uri data) {
        // Keep the activity and its temporary URI grant alive until the cache copy completes.
        new Thread(() -> {
            String path = UriFiles.materialize(this, data);
            runOnUiThread(() -> {
                if (path == null) {
                    fail();
                    return;
                }
                if (isFinishing() || isDestroyed()) {
                    new File(path).delete();
                    return;
                }
                try {
                    QuadNative.queueImport(path, importsResourcePack());
                    startActivity(new Intent(this, MainActivity.class));
                    finish();
                } catch (RuntimeException | LinkageError e) {
                    Log.e(TAG, "Failed to hand off external import", e);
                    fail();
                }
            });
        }, "phira-external-import").start();
    }

    protected boolean importsResourcePack() {
        return false;
    }

    private void fail() {
        Toast.makeText(this, R.string.import_read_failed, Toast.LENGTH_LONG).show();
        finish();
    }
}
