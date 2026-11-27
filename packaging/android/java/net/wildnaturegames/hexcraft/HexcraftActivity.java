package net.wildnaturegames.hexcraft;

import android.app.NativeActivity;
import android.content.ClipData;
import android.content.Intent;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.OpenableColumns;
import android.provider.Settings;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.util.ArrayList;

/**
 * Hexcraft's activity: the Rust app (libhexcraft.so) draws everything; this class only gives it
 * what NativeActivity can't: Android's own document picker, the images other apps send to
 * Hexcraft (Open with, Edit, Share), and reading those content:// files.
 *
 * The Rust side calls the public methods through JNI from its own thread.
 */
public class HexcraftActivity extends NativeActivity {
    private static final int PICK = 4242;

    /** Picked documents waiting for the Rust side; null while nothing has been answered. */
    private ArrayList<String> picked;
    /** Images other apps handed over and the Rust side hasn't taken yet. */
    private final ArrayList<String> incoming = new ArrayList<>();

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (savedInstanceState == null) {
            collect(getIntent());
        }
        askForFilesAccessOnce();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        collect(intent);
    }

    /** Keeps the images an Open with, Edit or Share intent carries. */
    private void collect(Intent intent) {
        if (intent == null) {
            return;
        }
        String action = intent.getAction();
        ArrayList<Uri> uris = new ArrayList<>();
        if (Intent.ACTION_VIEW.equals(action) || Intent.ACTION_EDIT.equals(action)) {
            if (intent.getData() != null) {
                uris.add(intent.getData());
            }
        } else if (Intent.ACTION_SEND.equals(action)) {
            Uri stream = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (stream != null) {
                uris.add(stream);
            }
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            ArrayList<Uri> streams = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (streams != null) {
                uris.addAll(streams);
            }
        }
        synchronized (incoming) {
            for (Uri uri : uris) {
                incoming.add(uri.toString());
            }
        }
    }

    /**
     * Saving anywhere in shared storage needs "All files access", which Android grants only in
     * Settings. Asks once, on the first launch.
     */
    private void askForFilesAccessOnce() {
        if (Build.VERSION.SDK_INT < 30 || Environment.isExternalStorageManager()) {
            return;
        }
        SharedPreferences prefs = getSharedPreferences("hexcraft", MODE_PRIVATE);
        if (prefs.getBoolean("askedFilesAccess", false)) {
            return;
        }
        prefs.edit().putBoolean("askedFilesAccess", true).apply();
        requestFilesAccess();
    }

    /** Opens the "All files access" switch for Hexcraft. */
    public void requestFilesAccess() {
        if (Build.VERSION.SDK_INT < 30) {
            return;
        }
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:" + getPackageName()));
                startActivity(intent);
            } catch (Exception e) {
                startActivity(new Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION));
            }
        });
    }

    /** Whether Hexcraft may read and write anywhere in shared storage. */
    public boolean hasFilesAccess() {
        return Build.VERSION.SDK_INT < 30 || Environment.isExternalStorageManager();
    }

    /** Shows Android's document picker for images and PSDs; the answer comes from takePicked. */
    public void pickDocuments(final boolean multiple) {
        synchronized (this) {
            picked = null;
        }
        runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                "image/*", "image/vnd.adobe.photoshop", "application/x-photoshop", "application/photoshop", "application/psd", "application/octet-stream",
            });
            intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple);
            try {
                startActivityForResult(intent, PICK);
            } catch (Exception e) {
                synchronized (HexcraftActivity.this) {
                    picked = new ArrayList<>();
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != PICK) {
            return;
        }
        ArrayList<String> uris = new ArrayList<>();
        if (resultCode == RESULT_OK && data != null) {
            ClipData clip = data.getClipData();
            if (clip != null) {
                for (int i = 0; i < clip.getItemCount(); i++) {
                    uris.add(clip.getItemAt(i).getUri().toString());
                }
            } else if (data.getData() != null) {
                uris.add(data.getData().toString());
            }
        }
        synchronized (this) {
            picked = uris;
        }
    }

    /** The picker's answer once it has come (empty when cancelled), else null. Taken once. */
    public synchronized String[] takePicked() {
        if (picked == null) {
            return null;
        }
        String[] out = picked.toArray(new String[0]);
        picked = null;
        return out;
    }

    /** The images other apps handed over since the last call; empty when none. */
    public String[] takeIncoming() {
        synchronized (incoming) {
            String[] out = incoming.toArray(new String[0]);
            incoming.clear();
            return out;
        }
    }

    /** The whole content of a content:// or file:// document, or null when it can't be read. */
    public byte[] readUri(String uri) {
        try (InputStream in = getContentResolver().openInputStream(Uri.parse(uri))) {
            if (in == null) {
                return null;
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[1 << 16];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        } catch (Exception e) {
            return null;
        }
    }

    /** The name the document is shown under (photo.jpg), or its last path segment. */
    public String displayName(String uri) {
        Uri parsed = Uri.parse(uri);
        try (Cursor c = getContentResolver().query(parsed, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (c != null && c.moveToFirst() && !c.isNull(0)) {
                return c.getString(0);
            }
        } catch (Exception e) {
            // Fall back to the path below.
        }
        String last = parsed.getLastPathSegment();
        return last != null ? last : "image";
    }

    /** The document's MIME type, or null. */
    public String mimeType(String uri) {
        try {
            return getContentResolver().getType(Uri.parse(uri));
        } catch (Exception e) {
            return null;
        }
    }
}
