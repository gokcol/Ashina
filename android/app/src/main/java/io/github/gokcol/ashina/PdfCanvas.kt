package io.github.gokcol.ashina

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PointF
import android.graphics.RectF
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import org.json.JSONArray
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.min

enum class Tool(val label: String) {
    READ("Read"), HIGHLIGHT("Highlight"), NOTE("Note"), DRAW("Draw"),
    SIGN("Handwritten signature"), FORM("Fill form")
}

data class Viewport(val zoom: Float, val x: Float, val y: Float)

class PdfCanvas(context: Context) : View(context) {
    private val paperShadow = context.getColor(R.color.ashina_paper_shadow)
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private var bitmap: Bitmap? = null
    private var size = PointF()
    private val paper = RectF()
    private var zoom = 1f
    private var offsetX = 0f
    private var offsetY = 0f
    private var guideStart: PointF? = null
    private var guideEnd: PointF? = null
    private var activePointer = MotionEvent.INVALID_POINTER_ID
    private var activeStroke: MutableList<PointF>? = null
    private val strokes = mutableListOf<List<PointF>>()
    private var usedMultiTouch = false
    var fingerDraw = true
    var marks = emptyList<RectF>()
        set(value) { field = value; invalidate() }

    var tool = Tool.READ
        set(value) {
            if (field == value) return
            field = value
            clearDraft()
        }
    var onTap: (PointF) -> Unit = {}
    var onHighlight: (PointF, PointF) -> Unit = { _, _ -> }
    var onRasterNeeded: () -> Unit = {}
    var onDraftChanged: () -> Unit = {}
    var onPageSwipe: (Int) -> Unit = {}

    private val scaleGesture = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(detector: ScaleGestureDetector): Boolean {
            scaleAt(zoom * detector.scaleFactor, detector.focusX, detector.focusY)
            return true
        }

        override fun onScaleEnd(detector: ScaleGestureDetector) { onRasterNeeded() }
    }).apply { isQuickScaleEnabled = false }

    private val gesture = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(event: MotionEvent) = true

        override fun onSingleTapConfirmed(event: MotionEvent): Boolean {
            if (usedMultiTouch) return false
            val point = pagePoint(event.x, event.y, false) ?: return false
            performClick()
            onTap(point)
            return true
        }

        override fun onDoubleTap(event: MotionEvent): Boolean {
            scaleAt(if (zoom < 1.1f) 2.5f else 1f, event.x, event.y)
            onRasterNeeded()
            return true
        }

        override fun onScroll(first: MotionEvent?, second: MotionEvent, dx: Float, dy: Float): Boolean {
            if (scaleGesture.isInProgress) return false
            offsetX -= dx
            offsetY -= dy
            positionPaper()
            invalidate()
            return true
        }

        override fun onFling(first: MotionEvent?, second: MotionEvent, vx: Float, vy: Float): Boolean {
            if (tool != Tool.READ || zoom > 1.01f || first == null || usedMultiTouch) return false
            val dx = second.x - first.x
            if (abs(dx) < 64f * resources.displayMetrics.density || abs(vx) < abs(vy) * 1.5f) return false
            onPageSwipe(if (dx < 0) 1 else -1)
            return true
        }
    })

    init {
        contentDescription = "PDF page"
        isClickable = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    fun setPage(value: PointF, reset: Boolean) {
        size = value
        if (reset) {
            bitmap = null
            zoom = 1f
            offsetX = 0f
            offsetY = 0f
        }
        positionPaper()
        invalidate()
    }

    fun clearPage() {
        size = PointF()
        bitmap = null
        marks = emptyList()
        invalidate()
    }

    fun setImage(image: Bitmap) {
        bitmap = image
        invalidate()
    }

    fun rasterScale() = baseScale() * zoom
    fun fitPage() {
        scaleAt(1f, width / 2f, height / 2f)
        onRasterNeeded()
    }

    fun viewport(): Viewport {
        if (paper.isEmpty) return Viewport(zoom, 0.5f, 0.5f)
        return Viewport(zoom, (width / 2f - paper.left) / paper.width(),
            (height / 2f - paper.top) / paper.height())
    }

    fun restoreViewport(value: Viewport) {
        if (size.x <= 0 || width <= 0 || height <= 0) return
        zoom = value.zoom.coerceIn(1f, 6f)
        offsetX = (0.5f - value.x) * size.x * rasterScale()
        offsetY = (0.5f - value.y) * size.y * rasterScale()
        positionPaper()
        invalidate()
    }

    val hasDraft get() = strokes.isNotEmpty()
    fun draftJson() = JSONArray().also { array ->
        for (stroke in strokes) array.put(JSONArray().also { row -> stroke.forEach { row.put(it.json()) } })
    }

    fun clearDraft() {
        activeStroke = null
        activePointer = MotionEvent.INVALID_POINTER_ID
        guideStart = null
        guideEnd = null
        strokes.clear()
        invalidate()
        onDraftChanged()
    }

    fun undoStroke() {
        if (strokes.isNotEmpty()) strokes.removeAt(strokes.lastIndex)
        invalidate()
        onDraftChanged()
    }

    private fun baseScale(): Float {
        if (size.x <= 0f || size.y <= 0f) return 1f
        val inset = 24f * resources.displayMetrics.density
        return min((width - inset).coerceAtLeast(1f) / size.x, (height - inset).coerceAtLeast(1f) / size.y)
    }

    private fun positionPaper() {
        if (size.x <= 0 || size.y <= 0) { paper.setEmpty(); return }
        val w = size.x * rasterScale()
        val h = size.y * rasterScale()
        val maxX = ((w - width) / 2).coerceAtLeast(0f)
        val maxY = ((h - height) / 2).coerceAtLeast(0f)
        offsetX = offsetX.coerceIn(-maxX, maxX)
        offsetY = offsetY.coerceIn(-maxY, maxY)
        val x = (width - w) / 2 + offsetX
        val y = (height - h) / 2 + offsetY
        paper.set(x, y, x + w, y + h)
    }

    private fun scaleAt(value: Float, x: Float, y: Float) {
        if (paper.isEmpty) return
        val u = (x - paper.left) / paper.width()
        val v = (y - paper.top) / paper.height()
        zoom = value.coerceIn(1f, 6f)
        offsetX = x - width / 2f + (0.5f - u) * size.x * rasterScale()
        offsetY = y - height / 2f + (0.5f - v) * size.y * rasterScale()
        positionPaper()
        invalidate()
    }

    private fun pagePoint(x: Float, y: Float, clamp: Boolean): PointF? {
        if (paper.isEmpty || (!clamp && !paper.contains(x, y))) return null
        return PointF(
            ((x - paper.left) / rasterScale()).coerceIn(0f, size.x),
            ((y - paper.top) / rasterScale()).coerceIn(0f, size.y)
        )
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        val previous = if (paper.isEmpty || oldw <= 0 || oldh <= 0) null else Viewport(zoom,
            (oldw / 2f - paper.left) / paper.width(), (oldh / 2f - paper.top) / paper.height())
        if (previous == null) positionPaper() else restoreViewport(previous)
        onRasterNeeded()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (paper.isEmpty) return
        paint.color = Color.WHITE
        paint.setShadowLayer(10f, 0f, 3f, paperShadow)
        canvas.drawRect(paper, paint)
        paint.clearShadowLayer()
        bitmap?.let { canvas.drawBitmap(it, null, paper, paint) }
        canvas.save()
        canvas.clipRect(paper)
        canvas.translate(paper.left, paper.top)
        val scale = rasterScale()
        canvas.scale(scale, scale)
        paint.color = if (tool == Tool.FORM) 0x443786df else 0x70ffaa20
        marks.forEach { canvas.drawRect(it, paint) }
        val start = guideStart
        val end = guideEnd
        if (start != null && end != null) {
            paint.color = 0x80ffbf32.toInt()
            paint.strokeWidth = 8f
            paint.strokeCap = Paint.Cap.ROUND
            canvas.drawLine(start.x, start.y, end.x, end.y, paint)
        }
        paint.color = if (tool == Tool.SIGN) 0xff12316b.toInt() else 0xff195cb8.toInt()
        paint.strokeWidth = 2f
        paint.strokeJoin = Paint.Join.ROUND
        paint.strokeCap = Paint.Cap.ROUND
        val path = Path()
        fun add(stroke: List<PointF>) {
            if (stroke.isEmpty()) return
            path.moveTo(stroke.first().x, stroke.first().y)
            for (index in 1 until stroke.size) path.lineTo(stroke[index].x, stroke[index].y)
        }
        strokes.forEach(::add)
        activeStroke?.let(::add)
        paint.style = Paint.Style.STROKE
        canvas.drawPath(path, paint)
        paint.style = Paint.Style.FILL
        canvas.restore()
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (paper.isEmpty) return false
        val action = event.actionMasked
        val drawing = tool == Tool.DRAW || tool == Tool.SIGN
        if (action == MotionEvent.ACTION_DOWN) {
            usedMultiTouch = false
            activePointer = MotionEvent.INVALID_POINTER_ID
            val point = pagePoint(event.x, event.y, false)
            if (point != null && tool == Tool.HIGHLIGHT) {
                guideStart = point
                guideEnd = point
            }
            if (point != null && drawing && (tool == Tool.SIGN || fingerDraw || event.getToolType(0) == MotionEvent.TOOL_TYPE_STYLUS)) {
                if (strokes.size < 400 && strokes.sumOf { it.size } < 23_000) {
                    activePointer = event.getPointerId(0)
                    activeStroke = mutableListOf(point)
                }
            }
        }
        val stylusStroke = isStylus(event)
        if (!stylusStroke) scaleGesture.onTouchEvent(event)
        if (action == MotionEvent.ACTION_POINTER_DOWN) {
            usedMultiTouch = true
            if (!stylusStroke) {
                activeStroke = null
                activePointer = MotionEvent.INVALID_POINTER_ID
                guideStart = null
                guideEnd = null
                invalidate()
            }
        }
        if (scaleGesture.isInProgress) {
            if (activePointer != MotionEvent.INVALID_POINTER_ID && !isStylus(event)) {
                activeStroke = null
                activePointer = MotionEvent.INVALID_POINTER_ID
            }
            guideStart = null
            guideEnd = null
            return true
        }
        if (action == MotionEvent.ACTION_CANCEL) {
            activeStroke = null
            activePointer = MotionEvent.INVALID_POINTER_ID
            guideStart = null
            guideEnd = null
            invalidate()
            return true
        }
        if (action == MotionEvent.ACTION_POINTER_UP && usedMultiTouch && !isStylus(event)) return true
        if (guideStart != null) {
            guideEnd = pagePoint(event.x, event.y, true)
            if (action == MotionEvent.ACTION_UP) {
                val first = guideStart!!
                val last = guideEnd ?: first
                guideStart = null
                guideEnd = null
                onHighlight(first, last)
            }
            invalidate()
            return true
        }
        val stroke = activeStroke
        val pointer = event.findPointerIndex(activePointer)
        if (stroke != null && pointer >= 0) {
            if (action == MotionEvent.ACTION_MOVE || action == MotionEvent.ACTION_UP ||
                (action == MotionEvent.ACTION_POINTER_UP && event.actionIndex == pointer)) {
                for (history in 0 until event.historySize) {
                    addPoint(stroke, event.getHistoricalX(pointer, history), event.getHistoricalY(pointer, history))
                }
                addPoint(stroke, event.getX(pointer), event.getY(pointer))
            }
            val finished = action == MotionEvent.ACTION_UP ||
                (action == MotionEvent.ACTION_POINTER_UP && event.actionIndex == pointer)
            if (finished) {
                if (event.flags and MotionEvent.FLAG_CANCELED == 0 && stroke.size >= 2) strokes.add(stroke)
                activeStroke = null
                activePointer = MotionEvent.INVALID_POINTER_ID
                onDraftChanged()
            }
            invalidate()
            return true
        }
        if (!usedMultiTouch || action == MotionEvent.ACTION_UP) gesture.onTouchEvent(event)
        return true
    }

    private fun isStylus(event: MotionEvent): Boolean {
        val pointer = event.findPointerIndex(activePointer)
        return pointer >= 0 && event.getToolType(pointer) == MotionEvent.TOOL_TYPE_STYLUS
    }

    private fun addPoint(stroke: MutableList<PointF>, x: Float, y: Float) {
        val point = pagePoint(x, y, true) ?: return
        val last = stroke.last()
        if (stroke.size < 1800 && hypot(point.x - last.x, point.y - last.y) > 0.25f) stroke.add(point)
    }
}
