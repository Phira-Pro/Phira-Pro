package org.flos.phirapro;

import android.content.Context;
import android.os.Build;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;
import android.util.Base64;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.security.KeyStore;
import java.security.SecureRandom;
import java.util.Arrays;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

final class LicenseDevice {
    private static final String KEYSTORE = "AndroidKeyStore";
    private static final String ALIAS = "phira-pro-device-v1";
    private static final int IV_BYTES = 12;

    private LicenseDevice() {}

    static synchronized String seed(Context context) throws Exception {
        AtomicFile file = new AtomicFile(new File(context.getNoBackupFilesDir(), "license-device-v1"));
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            return encode(privateSeed(file));
        }
        byte[] seed;
        try {
            byte[] stored = file.readFully();
            if (stored.length != IV_BYTES + 32 + 16) throw new IllegalStateException("Invalid encrypted device key");
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, wrappingKey(false), new GCMParameterSpec(128, stored, 0, IV_BYTES));
            seed = cipher.doFinal(stored, IV_BYTES, stored.length - IV_BYTES);
        } catch (FileNotFoundException absent) {
            seed = new byte[32];
            new SecureRandom().nextBytes(seed);
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, wrappingKey(true));
            byte[] iv = cipher.getIV();
            if (iv.length != IV_BYTES) throw new IllegalStateException("Invalid keystore nonce");
            FileOutputStream stream = file.startWrite();
            try {
                stream.write(iv);
                stream.write(cipher.doFinal(seed));
                file.finishWrite(stream);
            } catch (Exception error) {
                file.failWrite(stream);
                Arrays.fill(seed, (byte) 0);
                throw error;
            }
        }
        return encode(seed);
    }

    // Android 22 lacks the AES Keystore provider. Use app-private, non-backed-up
    // storage with the same ownership and persistence semantics.
    private static byte[] privateSeed(AtomicFile file) throws Exception {
        try {
            byte[] stored = file.readFully();
            if (stored.length != 32) throw new IllegalStateException("Invalid stored device key");
            return stored;
        } catch (FileNotFoundException absent) {
            byte[] seed = new byte[32];
            new SecureRandom().nextBytes(seed);
            FileOutputStream stream = file.startWrite();
            try {
                stream.write(seed);
                file.finishWrite(stream);
                return seed;
            } catch (Exception error) {
                file.failWrite(stream);
                Arrays.fill(seed, (byte) 0);
                throw error;
            }
        }
    }

    private static String encode(byte[] seed) {
        try {
            return Base64.encodeToString(seed, Base64.URL_SAFE | Base64.NO_WRAP | Base64.NO_PADDING);
        } finally {
            Arrays.fill(seed, (byte) 0);
        }
    }

    private static SecretKey wrappingKey(boolean create) throws Exception {
        KeyStore store = KeyStore.getInstance(KEYSTORE);
        store.load(null);
        if (store.getKey(ALIAS, null) instanceof SecretKey key) return key;
        if (!create) throw new IllegalStateException("Device wrapping key unavailable");
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE);
        generator.init(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return generator.generateKey();
    }
}
