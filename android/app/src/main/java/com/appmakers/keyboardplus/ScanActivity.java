package com.appmakers.keyboardplus;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.hardware.Camera;
import android.os.Bundle;
import android.view.Gravity;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.widget.FrameLayout;
import android.widget.Toast;
import com.appmakers.keyboardplus.sync.PairInfo;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.MultiFormatReader;
import com.google.zxing.NotFoundException;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.common.HybridBinarizer;
import java.io.IOException;

/** Reads the pairing code off the PC's screen. */
@SuppressWarnings("deprecation") // The old camera API is all a QR code needs.
public final class ScanActivity extends Activity implements SurfaceHolder.Callback, Camera.PreviewCallback {
    private final MultiFormatReader reader = new MultiFormatReader();
    private SurfaceView preview;
    private Camera camera;
    private boolean ready, done;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        preview = new SurfaceView(this);
        preview.getHolder().addCallback(this);
        FrameLayout frame = new FrameLayout(this);
        frame.addView(preview, new FrameLayout.LayoutParams(-1, -1, Gravity.CENTER));
        setContentView(frame);
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] {Manifest.permission.CAMERA}, 1);
        }
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) {
            start();
        } else {
            Toast.makeText(this, "The camera is needed to scan the code", Toast.LENGTH_LONG).show();
            finish();
        }
    }

    private void start() {
        if (!ready || camera != null
                || checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            return;
        }
        try {
            camera = Camera.open();
            if (camera == null) throw new IOException("no camera");
            Camera.Parameters parameters = camera.getParameters();
            if (parameters.getSupportedFocusModes().contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE)) {
                parameters.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
                camera.setParameters(parameters);
            }
            camera.setDisplayOrientation(90);
            camera.setPreviewDisplay(preview.getHolder());
            camera.setPreviewCallback(this);
            camera.startPreview();
        } catch (IOException | RuntimeException e) {
            Toast.makeText(this, "Could not open the camera", Toast.LENGTH_LONG).show();
            finish();
        }
    }

    private void stop() {
        if (camera == null) return;
        camera.setPreviewCallback(null);
        camera.stopPreview();
        camera.release();
        camera = null;
    }

    @Override
    public void onPreviewFrame(byte[] data, Camera source) {
        if (done) return;
        Camera.Size size = source.getParameters().getPreviewSize();
        try {
            // A QR code reads the same whichever way up the frame is.
            String text = reader.decodeWithState(new BinaryBitmap(new HybridBinarizer(new PlanarYUVLuminanceSource(
                    data, size.width, size.height, 0, 0, size.width, size.height, false)))).getText();
            PairInfo info = PairInfo.parse(text);
            if (info == null) return;
            done = true;
            Sync.get(this).pair(info);
            Toast.makeText(this, "Paired with " + info.name, Toast.LENGTH_LONG).show();
            finish();
        } catch (NotFoundException ignored) {
            // No code in this frame.
        } finally {
            reader.reset();
        }
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        ready = true;
        start();
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {}

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        ready = false;
        stop();
    }

    @Override
    protected void onPause() {
        stop();
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        start();
    }
}
