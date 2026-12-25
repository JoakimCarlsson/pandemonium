package io.github.joakimcarlsson.pandemonium.reach

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

/** Lets the app connect to a server on another network, and tells it when the phone changes networks. */
class ReachModule : Module() {
  /** The app. */
  private val context: Context
    get() = appContext.reactContext?.applicationContext ?: throw Exceptions.ReactContextLost()

  /**
   * Hears of the network the phone uses. A way opened on one network finds its feet on the next too
   * slowly, so it is closed when the phone changes networks and the app opens a new one.
   */
  private val networks = object : ConnectivityManager.NetworkCallback() {
    /** The network the phone used last, once it is known. */
    private var last: Network? = null

    /** The phone uses `network` now. */
    override fun onAvailable(network: Network) {
      val before = last
      last = network
      if (before != null && before != network) {
        Native.close()
        sendEvent("onNetworkChange")
      }
    }
  }

  /** What the app sees of the module. */
  override fun definition() = ModuleDefinition {
    Name("Reach")

    Events("onNetworkChange")

    OnStartObserving {
      context.getSystemService(ConnectivityManager::class.java)
        .registerDefaultNetworkCallback(networks)
    }

    OnStopObserving {
      context.getSystemService(ConnectivityManager::class.java)
        .unregisterNetworkCallback(networks)
    }

    AsyncFunction("open") { key: String, relay: String ->
      Native.open(context, key, relay)
    }

    Function("route") {
      when (Native.route()) {
        1 -> "direct"
        2 -> "relayed"
        else -> null
      }
    }
  }
}
