//! Python bindings of `bshb-hub`, for the Home Assistant integration.
//!
//! The bindings are thin: what an entity looks like in Home Assistant, how values are
//! computed and which requests a command sends is decided by the Rust crates, so other
//! consumers (such as an MQTT bridge) behave the same.

mod certificate;
mod convert;
mod errors;
mod hub;
mod testing;

use pyo3::prelude::*;

/// Worker threads of the runtime that runs every hub of the process: the work is I/O, so
/// two are plenty, also on a Raspberry Pi.
const WORKER_THREADS: usize = 2;

#[pymodule]
#[expect(
    clippy::used_underscore_items,
    reason = "the name Python imports (`bshb._core`)"
)]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    runtime
        .worker_threads(WORKER_THREADS)
        .thread_name("bshb-runtime")
        .enable_all();
    pyo3_async_runtimes::tokio::init(runtime);
    // Fails only if another extension of the process installed a `log` logger already.
    let _ = pyo3_log::try_init();
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<certificate::Certificate>()?;
    m.add_class::<hub::Hub>()?;
    m.add_class::<hub::UpdateStream>()?;
    m.add_class::<hub::Update>()?;
    // Only for bshb.testing.
    m.add_class::<testing::FakeController>()?;
    m.add_function(wrap_pyfunction!(certificate::generate_certificate, m)?)?;
    m.add_function(wrap_pyfunction!(hub::public_information, m)?)?;
    m.add_function(wrap_pyfunction!(hub::pair, m)?)?;
    Ok(())
}
