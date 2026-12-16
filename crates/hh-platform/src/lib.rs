use hh_core::{
    CpuCoreSnapshot, CpuSnapshot, DiskSnapshot, GpuSnapshot, MemorySnapshot, SystemInfoSnapshot,
    SystemSnapshot,
};
use nvml_wrapper::Nvml;
use sysinfo::{Disks, System};

#[cfg(windows)]
fn enable_standby_cache_privilege() -> Result<(), String> {
    use std::{ffi::c_void, ptr::null_mut};

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Luid {
        low_part: u32,
        high_part: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct LuidAndAttributes {
        luid: Luid,
        attributes: u32,
    }

    #[repr(C)]
    struct TokenPrivileges {
        privilege_count: u32,
        privileges: [LuidAndAttributes; 1],
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(
            process_handle: Handle,
            desired_access: u32,
            token_handle: *mut Handle,
        ) -> i32;
        fn LookupPrivilegeValueW(
            system_name: *const u16,
            name: *const u16,
            luid: *mut Luid,
        ) -> i32;
        fn AdjustTokenPrivileges(
            token_handle: Handle,
            disable_all_privileges: i32,
            new_state: *const TokenPrivileges,
            buffer_length: u32,
            previous_state: *mut TokenPrivileges,
            return_length: *mut u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CloseHandle(object: Handle) -> i32;
        fn GetCurrentProcess() -> Handle;
        fn GetLastError() -> u32;
        fn SetLastError(error: u32);
    }

    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
    const SE_PRIVILEGE_ENABLED: u32 = 0x0000_0002;
    const ERROR_NOT_ALL_ASSIGNED: u32 = 1300;

    let mut token = null_mut();
    if unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES,
            &mut token,
        )
    } == 0
    {
        return Err(format!(
            "Could not access the process token to enable SeProfileSingleProcessPrivilege: {}",
            std::io::Error::last_os_error()
        ));
    }

    let result = (|| {
        let privilege_name = "SeProfileSingleProcessPrivilege\0"
            .encode_utf16()
            .collect::<Vec<_>>();
        let mut luid = Luid::default();
        if unsafe { LookupPrivilegeValueW(null_mut(), privilege_name.as_ptr(), &mut luid) } == 0 {
            return Err(format!(
                "Could not find SeProfileSingleProcessPrivilege: {}",
                std::io::Error::last_os_error()
            ));
        }

        let privileges = TokenPrivileges {
            privilege_count: 1,
            privileges: [LuidAndAttributes {
                luid,
                attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        unsafe { SetLastError(0) };
        if unsafe {
            AdjustTokenPrivileges(
                token,
                0,
                &privileges,
                0,
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            return Err(format!(
                "Could not enable SeProfileSingleProcessPrivilege: {}",
                std::io::Error::last_os_error()
            ));
        }

        let last_error = unsafe { GetLastError() };
        if last_error == ERROR_NOT_ALL_ASSIGNED {
            return Err(
                "SeProfileSingleProcessPrivilege is not available to this process. Run Hardware Health as an administrator and try again."
                    .into(),
            );
        }

        Ok(())
    })();

    unsafe { CloseHandle(token) };
    result
}

#[cfg(windows)]
pub fn clear_standby_cache() -> Result<(), String> {
    use std::{ffi::c_void, mem::size_of};

    #[link(name = "ntdll")]
    extern "system" {
        fn NtSetSystemInformation(
            system_information_class: u32,
            system_information: *const c_void,
            system_information_length: u32,
        ) -> i32;
        fn RtlNtStatusToDosError(status: i32) -> u32;
    }

    // This command requires SeProfileSingleProcessPrivilege, which Windows normally disables.
    enable_standby_cache_privilege()?;

    // Windows native memory-list command for purging the standby page list.
    const SYSTEM_MEMORY_LIST_INFORMATION: u32 = 80;
    const MEMORY_PURGE_STANDBY_LIST: u32 = 4;

    let command = MEMORY_PURGE_STANDBY_LIST;
    let status = unsafe {
        NtSetSystemInformation(
            SYSTEM_MEMORY_LIST_INFORMATION,
            &command as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        )
    };

    if status >= 0 {
        return Ok(());
    }

    let windows_error = unsafe { RtlNtStatusToDosError(status) };
    let description = std::io::Error::from_raw_os_error(windows_error as i32);
    Err(format!(
        "Windows rejected standby-cache cleanup (NTSTATUS 0x{:08X}): {description}",
        status as u32
    ))
}

#[cfg(not(windows))]
pub fn clear_standby_cache() -> Result<(), String> {
    Err("Standby-cache cleanup is supported only on Windows.".into())
}

pub struct HardwareMonitor {
    system: System,
    disks: Disks,
    system_info: SystemInfoSnapshot,
    nvml: Option<Nvml>,
}

impl HardwareMonitor {
    pub fn new() -> Self {
        let mut system = System::new_all();
        system.refresh_all();
        let disks = Disks::new_with_refreshed_list();
        let system_info = SystemInfoSnapshot {
            host_name: System::host_name(),
            os_name: System::name(),
            os_version: System::long_os_version().or_else(System::os_version),
            kernel_version: System::kernel_version(),
            cpu_architecture: System::cpu_arch(),
            uptime_seconds: System::uptime(),
        };

        // NVML is optional: machines without a supported NVIDIA driver remain usable.
        let nvml = Nvml::init().ok();

        Self {
            system,
            disks,
            system_info,
            nvml,
        }
    }

    pub fn refresh(&mut self) -> SystemSnapshot {
        self.system.refresh_cpu_all();
        self.system.refresh_memory();
        self.disks.refresh();

        let cpu = self.cpu_snapshot();
        let gpus = self.gpu_snapshots();
        let mut system_info = self.system_info.clone();
        system_info.uptime_seconds = System::uptime();

        SystemSnapshot {
            captured_at: chrono::Utc::now(),
            cpu,
            memory: MemorySnapshot {
                used_bytes: self.system.used_memory(),
                total_bytes: self.system.total_memory(),
                available_bytes: self.system.available_memory(),
                swap_used_bytes: self.system.used_swap(),
                swap_total_bytes: self.system.total_swap(),
            },
            system: system_info,
            disks: self.disk_snapshots(),
            gpus,
        }
    }

    fn cpu_snapshot(&self) -> CpuSnapshot {
        let cpus = self.system.cpus();
        let usage = if cpus.is_empty() {
            0.0
        } else {
            cpus.iter().map(|cpu| cpu.cpu_usage()).sum::<f32>() / cpus.len() as f32
        };

        let first = cpus.first();
        CpuSnapshot {
            name: first
                .map(|cpu| cpu.brand().to_owned())
                .unwrap_or_else(|| "Unknown CPU".into()),
            logical_cores: cpus.len(),
            usage_percent: usage,
            frequency_mhz: first.map(|cpu| cpu.frequency()).unwrap_or(0),
            // CPU temperature is intentionally None until a reliable sensor provider is integrated.
            temperature_c: None,
            cores: cpus
                .iter()
                .map(|cpu| CpuCoreSnapshot {
                    name: cpu.name().to_owned(),
                    usage_percent: cpu.cpu_usage(),
                })
                .collect(),
        }
    }

    fn disk_snapshots(&self) -> Vec<DiskSnapshot> {
        self.disks
            .iter()
            .map(|disk| DiskSnapshot {
                name: disk.name().to_string_lossy().into_owned(),
                mount_point: disk.mount_point().display().to_string(),
                file_system: disk.file_system().to_string_lossy().into_owned(),
                total_bytes: disk.total_space(),
                available_bytes: disk.available_space(),
            })
            .collect()
    }

    fn gpu_snapshots(&self) -> Vec<GpuSnapshot> {
        let Some(nvml) = &self.nvml else {
            return vec![GpuSnapshot {
                name: "GPU telemetry unavailable".into(),
                vendor: "Unknown".into(),
                unavailable_reason: Some(
                    "NVML was not initialized. NVIDIA telemetry requires a compatible NVIDIA driver; AMD/Intel adapters are not integrated yet.".into()
                ),
                ..Default::default()
            }];
        };

        let mut result = Vec::new();
        if let Ok(count) = nvml.device_count() {
            for index in 0..count {
                let Ok(device) = nvml.device_by_index(index) else {
                    continue;
                };
                let name = device
                    .name()
                    .unwrap_or_else(|_| format!("NVIDIA GPU {index}"));
                let utilization = device.utilization_rates().ok();
                let temperature = device
                    .temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu)
                    .ok();
                let memory = device.memory_info().ok();
                let power = device.power_usage().ok().map(|mw| mw as f32 / 1000.0);

                result.push(GpuSnapshot {
                    name,
                    vendor: "NVIDIA".into(),
                    utilization_percent: utilization.map(|u| u.gpu),
                    temperature_c: temperature,
                    memory_used_mib: memory.as_ref().map(|m| m.used / 1024 / 1024),
                    memory_total_mib: memory.map(|m| m.total / 1024 / 1024),
                    power_watts: power,
                    unavailable_reason: None,
                });
            }
        }

        if result.is_empty() {
            result.push(GpuSnapshot {
                name: "NVIDIA GPU not detected".into(),
                vendor: "NVIDIA".into(),
                unavailable_reason: Some("NVML is available but did not report a GPU.".into()),
                ..Default::default()
            });
        }
        result
    }
}

impl Default for HardwareMonitor {
    fn default() -> Self {
        Self::new()
    }
}
