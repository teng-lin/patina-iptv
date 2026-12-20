package com.hantekllc.iptvrs.host

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.Matrix
import android.graphics.RectF
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.ImageReader
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.provider.Settings
import android.util.Log
import android.util.Size
import android.view.HapticFeedbackConstants
import android.view.Surface
import android.view.TextureView
import android.view.View
import com.longbridge.nsh.NshComponent
import com.longbridge.nsh.NshComponentContext
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.max

/** Reads a QR code off a gray camera image (`qr_reader.rs`). */
internal object QrReader {
    /**
     * The code in the middle square of [luma], whose [height] rows are [stride] bytes apart, or null.
     * When [anyText] is false, only Patina library codes are accepted; when true, any UTF-8 QR text.
     */
    external fun read(
        luma: ByteBuffer,
        width: Int,
        height: Int,
        stride: Int,
        anyText: Boolean,
    ): String?
}

/** How the camera's picture fills the viewfinder. Pure, for the unit tests. */
internal object ScannerPicture {
    /** Enough for a code across the room; more only takes longer to read. */
    private const val WIDTH = 1280
    private const val HEIGHT = 720

    /** The offered size closest to [WIDTH] × [HEIGHT], compared by pixels. */
    fun size(offered: List<Pair<Int, Int>>): Pair<Int, Int>? =
        offered.minByOrNull { (width, height) -> abs(width.toLong() * height - WIDTH.toLong() * HEIGHT) }

    /**
     * The picture's size as the texture shows it with the device held its
     * natural way: the texture already undoes the sensor's own rotation.
     */
    fun upright(
        width: Int,
        height: Int,
        sensorDegrees: Int,
    ): Pair<Int, Int> = if (sensorDegrees % 180 == 0) width to height else height to width

    /** The scale at which an [upright] picture covers the view, center cropped. */
    fun cover(
        upright: Pair<Int, Int>,
        displayDegrees: Int,
        viewWidth: Int,
        viewHeight: Int,
    ): Float {
        val (width, height) = if (displayDegrees % 180 == 0) upright else upright.second to upright.first
        return max(viewWidth.toFloat() / width, viewHeight.toFloat() / height)
    }
}

/**
 * Live QR code viewfinder (`tv.scanner`, `qr_scan.rs`): shows the camera and
 * reads frames until one holds a matching QR code, then stops the camera and
 * emits `code` `{"code"}` once. No picture is ever stored.
 *
 * The `mode` prop selects what codes are accepted: `"ticket"` (default) accepts
 * only Patina library sync codes, while `"text"` accepts any non-empty UTF-8
 * QR code (such as VPN links or configs).
 *
 * It asks for the camera permission when it appears, and again whenever its
 * `asks` prop grows; when Android no longer asks, that opens the app's page in
 * the system's settings. `camera` `{"state"}` reports `live`, `denied`
 * or `unavailable`. The camera runs only while the view is visible.
 */
internal class ScannerComponent(
    private val activity: Activity,
    private val context: NshComponentContext,
) : NshComponent {
    companion object {
        const val NAME = "tv.scanner"
        private const val REQUEST = 0x5CA

        /** The finder whose question is on screen; Android answers the activity. */
        private var asking: WeakReference<ScannerComponent>? = null

        /** The activity's `onRequestPermissionsResult`. */
        fun onPermissionAnswer(request: Int) {
            if (request != REQUEST) return
            val finder = asking?.get()
            asking = null
            finder?.answered()
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private val cameras = activity.getSystemService(CameraManager::class.java)
    private var thread: HandlerThread? = null
    private var device: CameraDevice? = null
    private var reader: ImageReader? = null
    private var surface: Surface? = null
    private var picture: Size? = null
    private var sensorDegrees = 0

    /** Bumped by every start and stop: callbacks of an earlier run are stale. */
    private var run = 0
    private var asked = false

    /** `null` until the first value, which may count presses for an earlier view. */
    private var asks: Int? = null

    /** Before the running question there was no sign that Android asks at all. */
    private var silent = false
    private var found = false
    private var state: String? = null

    /** Read on the scanner thread, updated from `setProp("mode", ...)` on main. */
    @Volatile
    private var anyText = false

    private val finder =
        object : TextureView(activity) {
            override fun onAttachedToWindow() {
                super.onAttachedToWindow()
                update()
            }

            override fun onDetachedFromWindow() {
                stop()
                super.onDetachedFromWindow()
            }

            override fun onWindowVisibilityChanged(visibility: Int) {
                super.onWindowVisibilityChanged(visibility)
                update()
            }

            /** Back from the permission dialog or the system's settings. */
            override fun onWindowFocusChanged(focused: Boolean) {
                super.onWindowFocusChanged(focused)
                if (focused) update()
            }
        }.apply {
            surfaceTextureListener =
                object : TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(
                        texture: SurfaceTexture,
                        width: Int,
                        height: Int,
                    ) = update()

                    override fun onSurfaceTextureSizeChanged(
                        texture: SurfaceTexture,
                        width: Int,
                        height: Int,
                    ) = fit()

                    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                        stop()
                        return true
                    }

                    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit
                }
        }

    override fun view(): View = finder

    override fun setProp(
        name: String,
        value: Any?,
    ) {
        when (name) {
            "mode" -> anyText = (value as? String) == "text"
            "asks" -> {
                val next = (value as? Number)?.toInt() ?: return
                val before = asks
                asks = next
                if (before != null && next > before) askAgain()
            }
        }
    }

    override fun destroy() = stop()

    private fun granted() = activity.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    private fun report(next: String) {
        if (state == next) return
        state = next
        context.emit("camera", mapOf("state" to next))
    }

    /** Starts or stops the camera to match what the user sees and allowed. */
    private fun update() {
        val shown = finder.isAttachedToWindow && finder.windowVisibility == View.VISIBLE
        when {
            !shown || found -> stop()
            !activity.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) -> report("unavailable")
            granted() -> if (finder.isAvailable && thread == null) start()
            !asked -> ask()
            asking?.get() !== this -> report("denied")
        }
    }

    private fun ask() {
        asked = true
        asking = WeakReference(this)
        activity.requestPermissions(arrayOf(Manifest.permission.CAMERA), REQUEST)
    }

    private fun answered() {
        val settled = silent && !activity.shouldShowRequestPermissionRationale(Manifest.permission.CAMERA)
        silent = false
        if (settled && !granted()) openSettings()
        update()
    }

    private fun askAgain() {
        if (granted()) return update()
        silent = !activity.shouldShowRequestPermissionRationale(Manifest.permission.CAMERA)
        ask()
    }

    private fun openSettings() {
        val page =
            Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", activity.packageName, null),
            )
        runCatching { activity.startActivity(page) }
            .onFailure { Log.w("nsh", "iptv scanner: no settings page", it) }
    }

    private fun fail(
        what: String,
        cause: Throwable? = null,
    ) {
        Log.w("nsh", "iptv scanner: $what", cause)
        stop()
        report("unavailable")
    }

    @SuppressLint("MissingPermission") // update() checks it.
    private fun start() {
        val manager = cameras ?: return report("unavailable")
        val current = ++run
        try {
            val id = camera(manager) ?: return report("unavailable")
            val facts = manager.getCameraCharacteristics(id)
            val offered = facts[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]?.getOutputSizes(ImageFormat.YUV_420_888)
            val (width, height) =
                ScannerPicture.size(offered.orEmpty().map { it.width to it.height }) ?: return report("unavailable")
            picture = Size(width, height)
            sensorDegrees = facts[CameraCharacteristics.SENSOR_ORIENTATION] ?: 0
            val worker = HandlerThread("patina-scanner").also { it.start() }
            thread = worker
            reader =
                ImageReader.newInstance(width, height, ImageFormat.YUV_420_888, 2).also {
                    it.setOnImageAvailableListener({ images -> read(images, current) }, Handler(worker.looper))
                }
            fit()
            val opened =
                object : CameraDevice.StateCallback() {
                    override fun onOpened(camera: CameraDevice) {
                        if (run != current) return camera.close()
                        device = camera
                        preview(camera, facts, current)
                    }

                    /** Another app took it: try again when the user is back. */
                    override fun onDisconnected(camera: CameraDevice) {
                        camera.close()
                        if (run == current) stop()
                    }

                    override fun onError(
                        camera: CameraDevice,
                        error: Int,
                    ) {
                        camera.close()
                        if (run == current) fail("camera error $error")
                    }
                }
            manager.openCamera(id, opened, main)
        } catch (e: Exception) {
            // The camera service throws many kinds: access, state, security.
            fail("the camera did not open", e)
        }
    }

    private fun camera(manager: CameraManager): String? {
        val ids = manager.cameraIdList
        return ids.firstOrNull {
            manager.getCameraCharacteristics(it)[CameraCharacteristics.LENS_FACING] == CameraCharacteristics.LENS_FACING_BACK
        } ?: ids.firstOrNull()
    }

    @Suppress("DEPRECATION") // SessionConfiguration needs API 28.
    private fun preview(
        camera: CameraDevice,
        facts: CameraCharacteristics,
        current: Int,
    ) {
        val texture = finder.surfaceTexture ?: return stop()
        val size = picture ?: return stop()
        val frames = reader?.surface ?: return stop()
        texture.setDefaultBufferSize(size.width, size.height)
        val shown = Surface(texture).also { surface = it }
        val focusModes = facts[CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES] ?: intArrayOf()
        val configured =
            object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(session: CameraCaptureSession) {
                    if (run != current) return
                    try {
                        val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
                        request.addTarget(shown)
                        request.addTarget(frames)
                        if (CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE in focusModes) {
                            request[CaptureRequest.CONTROL_AF_MODE] = CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE
                        }
                        session.setRepeatingRequest(request.build(), null, main)
                        report("live")
                    } catch (e: Exception) {
                        fail("the preview did not start", e)
                    }
                }

                override fun onConfigureFailed(session: CameraCaptureSession) {
                    if (run == current) fail("the preview was refused")
                }
            }
        try {
            camera.createCaptureSession(listOf(shown, frames), configured, main)
        } catch (e: Exception) {
            fail("no preview session", e)
        }
    }

    /** On the scanner's thread: reads the latest frame, skipping older ones. */
    private fun read(
        images: ImageReader,
        current: Int,
    ) {
        val code =
            try {
                images.acquireLatestImage()?.use { image ->
                    val luma = image.planes[0]
                    QrReader.read(luma.buffer, image.width, image.height, luma.rowStride, anyText)
                }
            } catch (_: IllegalStateException) {
                null // The camera went away under this frame.
            } ?: return
        main.post { if (run == current && !found) deliver(code) }
    }

    private fun deliver(code: String) {
        found = true
        stop()
        val confirm =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                HapticFeedbackConstants.CONFIRM
            } else {
                HapticFeedbackConstants.VIRTUAL_KEY
            }
        finder.performHapticFeedback(confirm)
        context.emit("code", mapOf("code" to code))
    }

    private fun stop() {
        run++
        device?.close()
        device = null
        surface?.release()
        surface = null
        // On the thread that reads: closing frees the frame it may be reading.
        val frames = reader
        val worker = thread
        reader = null
        thread = null
        if (worker != null) {
            Handler(worker.looper).post { frames?.close() }
            worker.quitSafely()
        }
    }

    /** Covers the view with the picture, upright however the device is held. */
    @Suppress("DEPRECATION") // Context.getDisplay needs API 30.
    private fun fit() {
        val size = picture ?: return
        val (viewWidth, viewHeight) = finder.width to finder.height
        if (viewWidth == 0 || viewHeight == 0) return
        val degrees = 90 * activity.windowManager.defaultDisplay.rotation
        val upright = ScannerPicture.upright(size.width, size.height, sensorDegrees)
        val view = RectF(0f, 0f, viewWidth.toFloat(), viewHeight.toFloat())
        val shown = RectF(0f, 0f, upright.first.toFloat(), upright.second.toFloat())
        shown.offset(view.centerX() - shown.centerX(), view.centerY() - shown.centerY())
        val scale = ScannerPicture.cover(upright, degrees, viewWidth, viewHeight)
        finder.setTransform(
            Matrix().apply {
                setRectToRect(view, shown, Matrix.ScaleToFit.FILL)
                postScale(scale, scale, view.centerX(), view.centerY())
                postRotate(-degrees.toFloat(), view.centerX(), view.centerY())
            },
        )
    }
}
