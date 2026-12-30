pub mod gpu;
pub mod nvml;
pub mod obs;
pub mod pdh;
pub mod rtss;
pub mod steamvr;
pub mod system;

/// Una fuente de datos que se lee una vez por segundo.
pub trait Source<T>: Send {
    fn read(&mut self) -> Option<T>;

    /// Informa del juego detectado (exe y PID). Por defecto no hace nada.
    fn set_game(&mut self, _exe: Option<&str>, _pid: Option<u32>) {}
}
