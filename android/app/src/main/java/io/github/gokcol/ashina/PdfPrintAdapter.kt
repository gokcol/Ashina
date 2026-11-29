package io.github.gokcol.ashina

import android.os.Bundle
import android.os.CancellationSignal
import android.os.OperationCanceledException
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import java.io.File
import java.io.IOException
import java.util.concurrent.Executor

internal class PdfPrintAdapter(
    private val snapshot: File,
    private val title: String,
    private val pageCount: Int,
    private val worker: Executor
) : PrintDocumentAdapter() {
    override fun onLayout(
        oldAttributes: PrintAttributes?, newAttributes: PrintAttributes?,
        cancellationSignal: CancellationSignal, callback: LayoutResultCallback, extras: Bundle?
    ) {
        if (cancellationSignal.isCanceled) {
            callback.onLayoutCancelled()
            return
        }
        val info = PrintDocumentInfo.Builder(title)
            .setPageCount(pageCount)
            .setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT)
            .build()
        callback.onLayoutFinished(info, oldAttributes == null)
    }

    override fun onWrite(
        pages: Array<PageRange>, destination: ParcelFileDescriptor,
        cancellationSignal: CancellationSignal, callback: WriteResultCallback
    ) {
        worker.execute {
            try {
                ParcelFileDescriptor.AutoCloseOutputStream(destination).use { output ->
                    cancellationSignal.throwIfCanceled()
                    snapshot.inputStream().use { input ->
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            cancellationSignal.throwIfCanceled()
                            val count = input.read(buffer)
                            if (count < 0) break
                            output.write(buffer, 0, count)
                        }
                    }
                }
                cancellationSignal.throwIfCanceled()
            } catch (_: OperationCanceledException) {
                callback.onWriteCancelled()
                return@execute
            } catch (_: IOException) {
                if (cancellationSignal.isCanceled) callback.onWriteCancelled()
                else callback.onWriteFailed("Could not write the PDF for printing")
                return@execute
            }
            // Send the original PDF bytes. The print spooler applies the user's
            // page range to this complete document.
            callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES))
        }
    }

    override fun onFinish() {
        worker.execute { snapshot.delete() }
    }
}
