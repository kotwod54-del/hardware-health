use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CpuSnapshot {
    pub name: String,
    pub logical_cores: usize,
    pub usage_percent: f32,
    pub frequency_mhz: u64,
    pub temperature_c: Option<f32>,
    #[serde(default)]
    pub cores: Vec<CpuCoreSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CpuCoreSnapshot {
    pub name: String,
    pub usage_percent: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GpuSnapshot {
    pub name: String,
    pub vendor: String,
    pub utilization_percent: Option<u32>,
    pub temperature_c: Option<u32>,
    pub memory_used_mib: Option<u64>,
    pub memory_total_mib: Option<u64>,
    pub power_watts: Option<f32>,
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MemorySnapshot {
    pub used_bytes: u64,
    pub total_bytes: u64,
    #[serde(default)]
    pub available_bytes: u64,
    #[serde(default)]
    pub swap_used_bytes: u64,
    #[serde(default)]
    pub swap_total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SystemInfoSnapshot {
    pub host_name: Option<String>,
    pub os_name: Option<String>,
    pub os_version: Option<String>,
    pub kernel_version: Option<String>,
    pub cpu_architecture: Option<String>,
    pub uptime_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DiskSnapshot {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub captured_at: DateTime<Utc>,
    pub cpu: CpuSnapshot,
    #[serde(default)]
    pub memory: MemorySnapshot,
    #[serde(default)]
    pub system: SystemInfoSnapshot,
    #[serde(default)]
    pub disks: Vec<DiskSnapshot>,
    pub gpus: Vec<GpuSnapshot>,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            captured_at: Utc::now(),
            cpu: CpuSnapshot::default(),
            memory: MemorySnapshot::default(),
            system: SystemInfoSnapshot::default(),
            disks: Vec::new(),
            gpus: Vec::new(),
        }
    }
}

/// A conservative status derived from observable telemetry, not physical silicon wear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthStatus {
    Good,
    Warning,
    Critical,
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub struct HealthAssessment {
    pub status: HealthStatus,
    pub score: Option<u8>,
    pub explanation: &'static str,
}

pub fn assess_cpu(cpu: &CpuSnapshot) -> HealthAssessment {
    let Some(temp) = cpu.temperature_c else {
        return HealthAssessment {
            status: HealthStatus::Unknown,
            score: None,
            explanation: "Temperature sensor unavailable; physical wear cannot be inferred.",
        };
    };

    let (status, score, explanation) = if temp >= 95.0 {
        (
            HealthStatus::Critical,
            35,
            "Very high reported CPU temperature.",
        )
    } else if temp >= 85.0 {
        (HealthStatus::Warning, 70, "High reported CPU temperature.")
    } else {
        (
            HealthStatus::Good,
            95,
            "No thermal concern from the current reading.",
        )
    };

    HealthAssessment {
        status,
        score: Some(score),
        explanation,
    }
}

pub fn assess_gpu(gpu: &GpuSnapshot) -> HealthAssessment {
    let Some(temp) = gpu.temperature_c else {
        return HealthAssessment {
            status: HealthStatus::Unknown,
            score: None,
            explanation: "GPU temperature sensor unavailable.",
        };
    };

    let (status, score, explanation) = if temp >= 90 {
        (
            HealthStatus::Critical,
            35,
            "Very high reported GPU temperature.",
        )
    } else if temp >= 83 {
        (HealthStatus::Warning, 70, "High reported GPU temperature.")
    } else {
        (
            HealthStatus::Good,
            95,
            "No thermal concern from the current reading.",
        )
    };

    HealthAssessment {
        status,
        score: Some(score),
        explanation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_temperature_health_thresholds() {
        let good = CpuSnapshot {
            temperature_c: Some(70.0),
            ..Default::default()
        };
        let warning = CpuSnapshot {
            temperature_c: Some(85.0),
            ..Default::default()
        };
        let critical = CpuSnapshot {
            temperature_c: Some(95.0),
            ..Default::default()
        };
        let unknown = CpuSnapshot::default();

        assert_eq!(assess_cpu(&good).status, HealthStatus::Good);
        assert_eq!(assess_cpu(&warning).status, HealthStatus::Warning);
        assert_eq!(assess_cpu(&critical).status, HealthStatus::Critical);
        assert_eq!(assess_cpu(&unknown).status, HealthStatus::Unknown);
    }

    #[test]
    fn gpu_temperature_health_thresholds() {
        let good = GpuSnapshot {
            temperature_c: Some(70),
            ..Default::default()
        };
        let warning = GpuSnapshot {
            temperature_c: Some(83),
            ..Default::default()
        };
        let critical = GpuSnapshot {
            temperature_c: Some(90),
            ..Default::default()
        };
        let unknown = GpuSnapshot::default();

        assert_eq!(assess_gpu(&good).status, HealthStatus::Good);
        assert_eq!(assess_gpu(&warning).status, HealthStatus::Warning);
        assert_eq!(assess_gpu(&critical).status, HealthStatus::Critical);
        assert_eq!(assess_gpu(&unknown).status, HealthStatus::Unknown);
    }
}
