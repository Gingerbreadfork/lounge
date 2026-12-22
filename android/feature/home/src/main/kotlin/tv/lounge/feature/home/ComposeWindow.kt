package tv.lounge.feature.home

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.ComposeView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner

/**
 * Compose in a window of its own, for what is drawn over another app. An activity would pause that
 * app. The window stands in for the owners an activity gives its content, from [open] to [close].
 */
class ComposeWindow(
    private val context: Context,
    /** Told of each key the window is given, before the content has it. */
    private val onKey: (KeyEvent) -> Unit = {},
    /** Back came up and nothing in the content took it. */
    private val onBack: () -> Unit,
) {
    private val windows = context.getSystemService(WindowManager::class.java)
    private var shown: Root? = null

    /** Puts [content] up at [place]. Throws when Android does not take the window, and leaves nothing behind. */
    fun open(place: WindowManager.LayoutParams, content: @Composable () -> Unit) {
        close()
        val root = Root(context)
        try {
            root.show(content)
            windows.addView(root, place)
        } catch (e: RuntimeException) {
            root.end()
            throw e
        }
        shown = root
    }

    /** Hands keys and touches back to the app underneath, while the content may still be drawn. */
    fun letGo() {
        val root = shown ?: return
        val place = root.layoutParams as? WindowManager.LayoutParams ?: return
        place.flags = place.flags or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
        runCatching { windows.updateViewLayout(root, place) }
    }

    /** Takes the window down at once. */
    fun close() {
        val root = shown ?: return
        shown = null
        runCatching { windows.removeViewImmediate(root) }
        root.end()
    }

    @SuppressLint("ViewConstructor")
    private inner class Root(context: Context) : FrameLayout(context), LifecycleOwner, SavedStateRegistryOwner, ViewModelStoreOwner {
        private val life = LifecycleRegistry(this)
        private val saved = SavedStateRegistryController.create(this)
        override val lifecycle: Lifecycle get() = life
        override val savedStateRegistry: SavedStateRegistry get() = saved.savedStateRegistry
        override val viewModelStore = ViewModelStore()

        fun show(content: @Composable () -> Unit) {
            saved.performRestore(null)
            setViewTreeLifecycleOwner(this)
            setViewTreeSavedStateRegistryOwner(this)
            setViewTreeViewModelStoreOwner(this)
            addView(ComposeView(context).apply { setContent(content) })
            life.currentState = Lifecycle.State.RESUMED
        }

        fun end() {
            life.currentState = Lifecycle.State.DESTROYED
            viewModelStore.clear()
        }

        override fun onAttachedToWindow() {
            super.onAttachedToWindow()
            hearBack(onBack)
        }

        override fun dispatchKeyEvent(event: KeyEvent): Boolean {
            onKey(event)
            if (super.dispatchKeyEvent(event)) return true
            if (event.keyCode != KeyEvent.KEYCODE_BACK) return false
            if (event.action == KeyEvent.ACTION_UP && !event.isCanceled) onBack()
            return true
        }
    }
}

/** Calls [onBack] for Back in the window this view is the root of, where Android from version 16 does not send Back as a key. */
internal fun View.hearBack(onBack: () -> Unit) {
    if (Build.VERSION.SDK_INT >= 36) {
        findOnBackInvokedDispatcher()?.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, OnBackInvokedCallback { onBack() })
    }
}
