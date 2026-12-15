use crate::error::{ForjaError, Result};
use std::collections::HashSet;
use std::net::TcpListener;
use std::sync::Mutex;

/// Asignador dinámico de puertos TCP locales para aislar procesos por worktree/sesión.
pub struct PortAllocator {
    start: u16,
    end: u16,
    allocated: Mutex<HashSet<u16>>,
}

impl Default for PortAllocator {
    fn default() -> Self {
        Self::new(18000, 28000)
    }
}

impl PortAllocator {
    pub fn new(start: u16, end: u16) -> Self {
        Self {
            start,
            end,
            allocated: Mutex::new(HashSet::new()),
        }
    }

    /// Reserva el primer puerto libre dentro del rango verificando disponibilidad real en `127.0.0.1`.
    pub fn allocate(&self) -> Result<u16> {
        let mut guard = self.allocated.lock().expect("mutex envenenado en PortAllocator");
        for port in self.start..=self.end {
            if guard.contains(&port) {
                continue;
            }
            if TcpListener::bind(("127.0.0.1", port)).is_ok() {
                guard.insert(port);
                return Ok(port);
            }
        }
        Err(ForjaError::NoPortsAvailable {
            start: self.start,
            end: self.end,
        })
    }

    /// Libera un puerto previamente asignado para permitir su reutilización.
    pub fn release(&self, port: u16) {
        let mut guard = self.allocated.lock().expect("mutex envenenado en PortAllocator");
        guard.remove(&port);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_unique_ports_and_reuses_after_release() {
        let allocator = PortAllocator::new(29100, 29110);
        let p1 = allocator.allocate().unwrap();
        let p2 = allocator.allocate().unwrap();
        assert_ne!(p1, p2);

        allocator.release(p1);
        let p3 = allocator.allocate().unwrap();
        assert_eq!(p3, p1);
    }
}
