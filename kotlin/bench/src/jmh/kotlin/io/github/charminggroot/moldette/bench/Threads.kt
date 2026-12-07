package io.github.charminggroot.moldette.bench

import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * A pool of `threads` threads that runs one task per thread and waits for all
 * of them. As in the scaling cases of the Rust benchmarks, each thread runs
 * the whole input.
 */
public class Workers(
    private val threads: Int,
) : AutoCloseable {
    private val pool: ExecutorService = Executors.newFixedThreadPool(threads)

    public fun run(work: () -> Unit) {
        val tasks = (0 until threads).map { pool.submit(work) }
        for (task in tasks) task.get()
    }

    override fun close() {
        pool.shutdown()
    }
}
