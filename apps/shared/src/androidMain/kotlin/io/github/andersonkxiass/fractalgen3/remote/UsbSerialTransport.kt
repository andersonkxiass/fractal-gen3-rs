package io.github.andersonkxiass.fractalgen3.remote

import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbEndpoint
import android.hardware.usb.UsbInterface
import android.hardware.usb.UsbManager
import io.github.andersonkxiass.fractalgen3.TransportException
import io.github.andersonkxiass.fractalgen3.UsbTransport

/**
 * The unit's USB serial port (CDC ACM) over Android's USB host API.
 *
 * Only the serial interfaces are claimed; the unit's audio interfaces stay
 * with the system.
 */
class UsbSerialTransport private constructor(
    private val connection: UsbDeviceConnection,
    private val dataInterface: UsbInterface,
    private val inEndpoint: UsbEndpoint,
    private val outEndpoint: UsbEndpoint,
) : UsbTransport, AutoCloseable {

    override fun send(bytes: ByteArray) {
        var offset = 0
        while (offset < bytes.size) {
            val n = connection.bulkTransfer(outEndpoint, bytes, offset, bytes.size - offset, WRITE_TIMEOUT_MS)
            if (n <= 0) throw TransportException.Failed("USB write failed after $offset of ${bytes.size} bytes")
            offset += n
        }
    }

    override fun recv(maxLen: UInt, timeoutMs: UInt): ByteArray {
        val buffer = ByteArray(minOf(maxLen.toInt(), MAX_READ))
        val n = connection.bulkTransfer(inEndpoint, buffer, buffer.size, timeoutMs.toInt().coerceAtLeast(1))
        // A negative count is a timeout here: the unit had nothing to send.
        return if (n > 0) buffer.copyOf(n) else ByteArray(0)
    }

    override fun close() {
        connection.releaseInterface(dataInterface)
        connection.close()
    }

    companion object {
        private const val WRITE_TIMEOUT_MS = 2000
        private const val MAX_READ = 16384

        // CDC ACM: SET_CONTROL_LINE_STATE with DTR and RTS, so the unit starts talking.
        private const val REQUEST_TYPE_CLASS_INTERFACE = 0x21
        private const val SET_CONTROL_LINE_STATE = 0x22
        private const val DTR_AND_RTS = 0x03

        /** Opens the serial port of a device the app already has permission for. */
        fun open(manager: UsbManager, device: UsbDevice): UsbSerialTransport {
            val interfaces = (0 until device.interfaceCount).map(device::getInterface)
            val control = interfaces.firstOrNull { it.interfaceClass == UsbConstants.USB_CLASS_COMM }
            val data = interfaces.firstOrNull { it.interfaceClass == UsbConstants.USB_CLASS_CDC_DATA }
                ?: throw TransportException.Failed("the device has no serial data interface")
            val endpoints = (0 until data.endpointCount).map(data::getEndpoint)
                .filter { it.type == UsbConstants.USB_ENDPOINT_XFER_BULK }
            val inEp = endpoints.firstOrNull { it.direction == UsbConstants.USB_DIR_IN }
            val outEp = endpoints.firstOrNull { it.direction == UsbConstants.USB_DIR_OUT }
            if (inEp == null || outEp == null) throw TransportException.Failed("the serial interface has no bulk endpoints")

            val connection = manager.openDevice(device)
                ?: throw TransportException.Failed("cannot open the USB device")
            if (!connection.claimInterface(data, true)) {
                connection.close()
                throw TransportException.Failed("cannot claim the serial interface")
            }
            if (control != null) {
                connection.controlTransfer(
                    REQUEST_TYPE_CLASS_INTERFACE, SET_CONTROL_LINE_STATE, DTR_AND_RTS, control.id, null, 0, 1000,
                )
            }
            return UsbSerialTransport(connection, data, inEp, outEp).also { it.drain() }
        }
    }

    /** Discards anything the unit sent before this connection. */
    private fun drain() {
        while (recv(MAX_READ.toUInt(), 50u).isNotEmpty()) Unit
    }
}
