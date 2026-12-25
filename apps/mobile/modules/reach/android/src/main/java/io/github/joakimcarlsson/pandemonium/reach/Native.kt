package io.github.joakimcarlsson.pandemonium.reach

import android.content.Context

/** The functions of the Rust crate `pm-reach`, which does the connecting. */
internal object Native {
  init {
    System.loadLibrary("pm_reach")
  }

  /**
   * Opens the way to a server on another network, or keeps the one that is open.
   *
   * @param context The app, which the phone's DNS servers are asked through.
   * @param key The key the server is known by.
   * @param relay The address of the relay it is found at.
   * @return The port of the phone that leads to the server.
   * @throws java.io.IOException When there is no way.
   */
  external fun open(context: Context, key: String, relay: String): Int

  /** Closes the way that is open, with the connections through it. */
  external fun close()

  /**
   * How the connection travels now.
   *
   * @return 1 straight to the server, 2 through the relay, 0 when nothing is connected.
   */
  external fun route(): Int
}
