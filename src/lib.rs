use std::{fs::File, io::Read};

use napi::{Env, Error, Result, bindgen_prelude::Object};
use napi_derive::napi;

const MEMINFO_PATH: &str = "/proc/meminfo";

/// Swap information in bytes.
#[napi(object)]
#[derive(Debug, PartialEq)]
pub struct Swap {
    /// `SwapTotal`.
    pub total: f64,
    /// `SwapTotal - SwapFree`.
    pub used:  f64,
    /// `SwapFree`.
    pub free:  f64,
    /// `SwapCached`.
    pub cache: f64,
}

/// Memory information in bytes.
#[napi(object)]
#[derive(Debug, PartialEq)]
pub struct Mem {
    /// `MemTotal`.
    pub total:     f64,
    /// `MemTotal - MemAvailable`.
    pub used:      f64,
    /// `MemFree`.
    pub free:      f64,
    /// `Shmem`.
    pub shared:    f64,
    /// `Buffers`.
    pub buffers:   f64,
    /// `Cached + SReclaimable`.
    pub cache:     f64,
    /// `MemAvailable`.
    pub available: f64,
}

/// Memory information in the same format as the `free` command.
#[napi(object)]
#[derive(Debug, PartialEq)]
pub struct Free {
    pub mem:  Mem,
    pub swap: Swap,
}

/// Gets all fields from `/proc/meminfo`. The values are in bytes, except the `HugePages_*` fields, which are page counts.
#[napi(ts_return_type = "Record<string, number>")]
pub fn meminfo(env: &Env) -> Result<Object<'_>> {
    let content = read_meminfo()?;

    let mut obj = Object::new(env)?;

    for entry in parse_meminfo(&content) {
        let (label, value) = entry?;

        obj.set(label, value as f64)?;
    }

    Ok(obj)
}

/// Gets data from `/proc/meminfo` and calculates it in the same way as the `free` command (procps-ng 4).
#[napi]
pub fn free() -> Result<Free> {
    let content = read_meminfo()?;

    calculate_free(&content)
}

fn read_meminfo() -> Result<String> {
    // Files in `/proc` always report a size of 0, so reserve enough space to read the whole file at once.
    let mut content = String::with_capacity(4096);

    File::open(MEMINFO_PATH)?.read_to_string(&mut content)?;

    Ok(content)
}

/// Parses the content of `/proc/meminfo` into `(label, value)` pairs. Values in `kB` are converted to bytes.
fn parse_meminfo(content: &str) -> impl Iterator<Item = Result<(&str, u64)>> {
    content.lines().filter(|line| !line.is_empty()).map(parse_line)
}

fn parse_line(line: &str) -> Result<(&str, u64)> {
    let invalid = || Error::from_reason(format!("invalid line in {MEMINFO_PATH}: {line:?}"));

    let (label, rest) = line.split_once(':').ok_or_else(invalid)?;

    let mut tokens = rest.split_ascii_whitespace();

    let value: u64 = tokens.next().and_then(|v| v.parse().ok()).ok_or_else(invalid)?;

    let value = match (tokens.next(), tokens.next()) {
        // `HugePages_*` fields are page counts, so they have no unit.
        (None, _) => value,
        (Some("kB"), None) => value.checked_mul(1024).ok_or_else(invalid)?,
        _ => return Err(invalid()),
    };

    Ok((label, value))
}

fn calculate_free(content: &str) -> Result<Free> {
    const FIELDS: [&str; 10] = [
        "MemTotal",
        "MemFree",
        "MemAvailable",
        "Buffers",
        "Cached",
        "SReclaimable",
        "Shmem",
        "SwapTotal",
        "SwapFree",
        "SwapCached",
    ];
    const MEM_AVAILABLE_INDEX: usize = 2;

    let mut values = [None; FIELDS.len()];
    let mut remaining = FIELDS.len();

    for entry in parse_meminfo(content) {
        let (label, value) = entry?;

        if let Some(i) = FIELDS.iter().position(|&field| field == label)
            && values[i].replace(value).is_none()
        {
            remaining -= 1;

            if remaining == 0 {
                break;
            }
        }
    }

    let mut fields = [0u64; FIELDS.len()];

    for (i, value) in values.into_iter().enumerate() {
        fields[i] = match value {
            Some(value) => value,
            // Linux kernels before 3.14 have no `MemAvailable`. It is handled below.
            None if i == MEM_AVAILABLE_INDEX => 0,
            None => {
                return Err(Error::from_reason(format!(
                    "`{}` is missing in {MEMINFO_PATH}",
                    FIELDS[i]
                )));
            },
        };
    }

    let [
        mem_total,
        mem_free,
        mem_available,
        buffers,
        cached,
        s_reclaimable,
        shmem,
        swap_total,
        swap_free,
        swap_cached,
    ] = fields;

    // Same as procps-ng, use `MemFree` if `MemAvailable` is missing or larger than `MemTotal` (in LXC containers).
    let mem_available =
        if mem_available == 0 || mem_available > mem_total { mem_free } else { mem_available };

    let mem = Mem {
        total:     mem_total as f64,
        used:      mem_total.saturating_sub(mem_available) as f64,
        free:      mem_free as f64,
        shared:    shmem as f64,
        buffers:   buffers as f64,
        cache:     cached.saturating_add(s_reclaimable) as f64,
        available: mem_available as f64,
    };

    let swap = Swap {
        total: swap_total as f64,
        used:  swap_total.saturating_sub(swap_free) as f64,
        free:  swap_free as f64,
        cache: swap_cached as f64,
    };

    Ok(Free {
        mem,
        swap,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMINFO: &str = "\
MemTotal:       65083028 kB
MemFree:         1296604 kB
MemAvailable:   43670404 kB
Buffers:            3676 kB
Cached:         39982012 kB
SwapCached:         1296 kB
Active:          7901628 kB
Inactive:       48204512 kB
Active(anon):    5383812 kB
Inactive(anon): 11966872 kB
Active(file):    2517816 kB
Inactive(file): 36237640 kB
Unevictable:       91616 kB
Mlocked:             184 kB
SwapTotal:       8000508 kB
SwapFree:        7700432 kB
Zswap:                 0 kB
Zswapped:              0 kB
Dirty:              1440 kB
Writeback:             0 kB
AnonPages:      16211716 kB
Mapped:          2400728 kB
Shmem:           1230236 kB
KReclaimable:    4689924 kB
Slab:            6450324 kB
SReclaimable:    4689924 kB
SUnreclaim:      1760400 kB
KernelStack:       55232 kB
PageTables:       187416 kB
SecPageTables:      8148 kB
NFS_Unstable:          0 kB
Bounce:                0 kB
WritebackTmp:          0 kB
CommitLimit:    40542020 kB
Committed_AS:   78933316 kB
VmallocTotal:   34359738367 kB
VmallocUsed:      186388 kB
VmallocChunk:          0 kB
Percpu:            26016 kB
HardwareCorrupted:     0 kB
AnonHugePages:     77824 kB
ShmemHugePages:    24576 kB
ShmemPmdMapped:        0 kB
FileHugePages:         0 kB
FilePmdMapped:         0 kB
CmaTotal:              0 kB
CmaFree:               0 kB
Unaccepted:            0 kB
Balloon:               0 kB
HugePages_Total:      16
HugePages_Free:       12
HugePages_Rsvd:        0
HugePages_Surp:        0
Hugepagesize:       2048 kB
Hugetlb:           32768 kB
DirectMap4k:    12155112 kB
DirectMap2M:    53143552 kB
DirectMap1G:     3145728 kB
";

    #[test]
    fn parse_entries() {
        let entries = parse_meminfo(MEMINFO).collect::<Result<Vec<_>>>().unwrap();

        assert_eq!(58, entries.len());
        assert_eq!(("MemTotal", 65083028 * 1024), entries[0]);
        assert_eq!(("Active(anon)", 5383812 * 1024), entries[8]);
        assert_eq!(("HugePages_Total", 16), entries[49]);
        assert_eq!(("HugePages_Free", 12), entries[50]);
        assert_eq!(("Hugepagesize", 2048 * 1024), entries[53]);
    }

    #[test]
    fn calculate() {
        let kib = |v: u64| (v * 1024) as f64;

        assert_eq!(
            Free {
                mem:  Mem {
                    total:     kib(65083028),
                    used:      kib(65083028 - 43670404),
                    free:      kib(1296604),
                    shared:    kib(1230236),
                    buffers:   kib(3676),
                    cache:     kib(39982012 + 4689924),
                    available: kib(43670404),
                },
                swap: Swap {
                    total: kib(8000508),
                    used:  kib(8000508 - 7700432),
                    free:  kib(7700432),
                    cache: kib(1296),
                },
            },
            calculate_free(MEMINFO).unwrap()
        );
    }
}
