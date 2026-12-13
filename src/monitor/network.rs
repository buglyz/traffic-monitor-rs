use std::collections::HashMap;
use std::time::Instant;

use crate::config::AdapterSelection;

/// Snapshot metadata for a single network interface.
#[derive(Debug, Clone)]
pub struct AdapterInfo {
    pub luid: u64,
    pub alias: String,
    pub description: String,
    pub ipv4: String,
    pub mac: String,
    pub is_up: bool,
    pub link_speed_bps: u64,
    pub in_octets: u64,
    pub out_octets: u64,
    pub up_speed_bps: f64,
    pub down_speed_bps: f64,
}

/// Output of one network sampling tick.
#[derive(Debug, Clone, Default)]
pub struct NetworkSample {
    pub active_adapter_name: String,
    pub up_speed_bps: f64,
    pub down_speed_bps: f64,
    pub up_delta_bytes: u64,
    pub down_delta_bytes: u64,
    pub adapters: Vec<AdapterInfo>,
}

struct PrevCounters {
    in_octets: u64,
    out_octets: u64,
}

/// Stateful Windows network throughput monitor based on `GetIfTable2`.
pub struct NetworkMonitor {
    prev_counters: HashMap<u64, PrevCounters>,
    last_sample_at: Option<Instant>,
    auto_selected_luid: Option<u64>,
}

impl Default for NetworkMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkMonitor {
    pub fn new() -> Self {
        Self {
            prev_counters: HashMap::new(),
            last_sample_at: None,
            auto_selected_luid: None,
        }
    }

    pub fn sample(&mut self, selection: &AdapterSelection) -> NetworkSample {
        let now = Instant::now();
        let elapsed_secs = self
            .last_sample_at
            .map(|prev| now.duration_since(prev).as_secs_f64().max(0.05))
            .unwrap_or(1.0);
        let has_prev = self.last_sample_at.is_some();
        self.last_sample_at = Some(now);

        let mut adapters = query_adapters();
        let mut deltas: HashMap<u64, (u64, u64)> = HashMap::with_capacity(adapters.len());

        for adapter in &mut adapters {
            if let Some(prev) = self.prev_counters.get(&adapter.luid)
                && has_prev
            {
                let in_delta = adapter.in_octets.saturating_sub(prev.in_octets);
                let out_delta = adapter.out_octets.saturating_sub(prev.out_octets);
                adapter.down_speed_bps = in_delta as f64 / elapsed_secs;
                adapter.up_speed_bps = out_delta as f64 / elapsed_secs;
                deltas.insert(adapter.luid, (out_delta, in_delta));
            }
            self.prev_counters.insert(
                adapter.luid,
                PrevCounters {
                    in_octets: adapter.in_octets,
                    out_octets: adapter.out_octets,
                },
            );
        }

        let (active_name, up_delta, down_delta, up_speed, down_speed) = match selection {
            AdapterSelection::All => {
                let mut sum_up = 0u64;
                let mut sum_down = 0u64;
                for adapter in &adapters {
                    if adapter.is_up
                        && let Some((u, d)) = deltas.get(&adapter.luid)
                    {
                        sum_up = sum_up.saturating_add(*u);
                        sum_down = sum_down.saturating_add(*d);
                    }
                }
                (
                    "全部连接".to_owned(),
                    sum_up,
                    sum_down,
                    sum_up as f64 / elapsed_secs,
                    sum_down as f64 / elapsed_secs,
                )
            }
            AdapterSelection::Specific { luid, name } => {
                if let Some(adapter) = adapters.iter().find(|a| a.luid == *luid) {
                    let (u, d) = deltas.get(&adapter.luid).copied().unwrap_or((0, 0));
                    (
                        adapter.alias.clone(),
                        u,
                        d,
                        adapter.up_speed_bps,
                        adapter.down_speed_bps,
                    )
                } else {
                    (format!("{name} (离线)"), 0, 0, 0.0, 0.0)
                }
            }
            AdapterSelection::Auto => {
                let chosen_luid = self.pick_auto_adapter(&adapters, &deltas);
                if let Some(luid) = chosen_luid
                    && let Some(adapter) = adapters.iter().find(|a| a.luid == luid)
                {
                    let (u, d) = deltas.get(&luid).copied().unwrap_or((0, 0));
                    (
                        adapter.alias.clone(),
                        u,
                        d,
                        adapter.up_speed_bps,
                        adapter.down_speed_bps,
                    )
                } else {
                    ("未连接".to_owned(), 0, 0, 0.0, 0.0)
                }
            }
        };

        NetworkSample {
            active_adapter_name: active_name,
            up_speed_bps: up_speed,
            down_speed_bps: down_speed,
            up_delta_bytes: up_delta,
            down_delta_bytes: down_delta,
            adapters,
        }
    }

    fn pick_auto_adapter(
        &mut self,
        adapters: &[AdapterInfo],
        deltas: &HashMap<u64, (u64, u64)>,
    ) -> Option<u64> {
        let busiest = adapters
            .iter()
            .filter(|a| a.is_up)
            .filter_map(|a| {
                let (u, d) = deltas.get(&a.luid).copied().unwrap_or((0, 0));
                let traffic = u.saturating_add(d);
                (traffic > 0).then_some((a.luid, traffic))
            })
            .max_by_key(|&(_, traffic)| traffic)
            .map(|(luid, _)| luid);

        if let Some(luid) = busiest {
            self.auto_selected_luid = Some(luid);
            return Some(luid);
        }

        if let Some(existing) = self.auto_selected_luid
            && adapters.iter().any(|a| a.luid == existing && a.is_up)
        {
            return Some(existing);
        }

        let fallback = adapters
            .iter()
            .find(|a| a.is_up && !a.ipv4.is_empty())
            .or_else(|| adapters.iter().find(|a| a.is_up))
            .map(|a| a.luid);
        self.auto_selected_luid = fallback;
        fallback
    }
}

#[cfg(windows)]
fn query_adapters() -> Vec<AdapterInfo> {
    use std::ffi::c_void;

    use windows::Win32::Foundation::NO_ERROR;
    use windows::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_TABLE2,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

    let ip_map = query_ipv4_map();
    let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();

    // SAFETY: `table_ptr` receives an OS-allocated MIB_IF_TABLE2 freed below with `FreeMibTable`.
    let status = unsafe { GetIfTable2(&mut table_ptr) };
    if status != NO_ERROR || table_ptr.is_null() {
        return Vec::new();
    }

    let mut result = Vec::new();
    // SAFETY: `table_ptr` is non-null and valid until `FreeMibTable` is called.
    unsafe {
        let count = (*table_ptr).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
        for row in rows {
            if row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            // Skip pure filter/tunnel sub-interfaces without physical address unless they carry IPv4.
            let has_ip = ip_map.contains_key(&row.InterfaceIndex);
            let is_up = row.OperStatus == IfOperStatusUp;
            if row.PhysicalAddressLength == 0 && !has_ip {
                continue;
            }
            if !is_up && row.InOctets == 0 && row.OutOctets == 0 && !has_ip {
                continue;
            }

            let alias = utf16_array_to_string(&row.Alias);
            let description = utf16_array_to_string(&row.Description);
            let mac = format_mac(&row.PhysicalAddress, row.PhysicalAddressLength as usize);
            let ipv4 = ip_map.get(&row.InterfaceIndex).cloned().unwrap_or_default();

            result.push(AdapterInfo {
                luid: row.InterfaceLuid.Value,
                alias: if alias.is_empty() {
                    description.clone()
                } else {
                    alias
                },
                description,
                ipv4,
                mac,
                is_up,
                link_speed_bps: row.ReceiveLinkSpeed.max(row.TransmitLinkSpeed),
                in_octets: row.InOctets,
                out_octets: row.OutOctets,
                up_speed_bps: 0.0,
                down_speed_bps: 0.0,
            });
        }
        FreeMibTable(table_ptr.cast::<c_void>());
    }

    result.sort_by(|a, b| b.is_up.cmp(&a.is_up).then_with(|| a.alias.cmp(&b.alias)));
    result
}

#[cfg(windows)]
fn query_ipv4_map() -> HashMap<u32, String> {
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{GetIpAddrTable, MIB_IPADDRTABLE};

    let mut map = HashMap::new();
    let mut size: u32 = 0;

    // SAFETY: Querying required buffer size with null pointer.
    let first = unsafe { GetIpAddrTable(None, &mut size, false) };
    if first != ERROR_INSUFFICIENT_BUFFER.0 || size == 0 {
        return map;
    }

    let mut buffer = vec![0u8; size as usize];
    let table_ptr = buffer.as_mut_ptr().cast::<MIB_IPADDRTABLE>();
    // SAFETY: `buffer` is allocated with `size` bytes as requested by `GetIpAddrTable`.
    let status = unsafe { GetIpAddrTable(Some(table_ptr), &mut size, false) };
    if status != NO_ERROR.0 {
        return map;
    }

    // SAFETY: `table_ptr` points into `buffer` which holds `dwNumEntries` valid rows.
    unsafe {
        let count = (*table_ptr).dwNumEntries as usize;
        let rows = std::slice::from_raw_parts((*table_ptr).table.as_ptr(), count);
        for row in rows {
            let bytes = row.dwAddr.to_ne_bytes();
            if bytes == [0, 0, 0, 0] || bytes[0] == 127 {
                continue;
            }
            let ip_str = format!("{}.{}.{}.{}", bytes[0], bytes[1], bytes[2], bytes[3]);
            map.entry(row.dwIndex).or_insert(ip_str);
        }
    }
    map
}

#[cfg(windows)]
fn utf16_array_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_owned()
}

#[cfg(windows)]
fn format_mac(addr: &[u8], len: usize) -> String {
    let count = len.min(addr.len());
    if count == 0 {
        return "--".to_owned();
    }
    addr[..count]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(not(windows))]
fn query_adapters() -> Vec<AdapterInfo> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(luid: u64, is_up: bool, ipv4: &str) -> AdapterInfo {
        AdapterInfo {
            luid,
            alias: format!("adapter-{luid}"),
            description: String::new(),
            ipv4: ipv4.to_owned(),
            mac: String::new(),
            is_up,
            link_speed_bps: 0,
            in_octets: 0,
            out_octets: 0,
            up_speed_bps: 0.0,
            down_speed_bps: 0.0,
        }
    }

    #[test]
    fn auto_selection_chooses_busy_online_adapter() {
        let adapters = [
            adapter(1, true, "192.0.2.1"),
            adapter(2, true, "192.0.2.2"),
            adapter(3, false, "192.0.2.3"),
        ];
        let deltas = HashMap::from([
            (1, (20, 30)),
            (2, (60, 50)),
            (3, (1000, 1000)),
        ]);
        let mut monitor = NetworkMonitor::new();

        assert_eq!(monitor.pick_auto_adapter(&adapters, &deltas), Some(2));
        assert_eq!(monitor.auto_selected_luid, Some(2));
    }

    #[test]
    fn auto_selection_keeps_live_adapter_when_idle() {
        let adapters = [
            adapter(1, true, "192.0.2.1"),
            adapter(2, true, ""),
        ];
        let mut monitor = NetworkMonitor::new();
        monitor.auto_selected_luid = Some(2);

        assert_eq!(monitor.pick_auto_adapter(&adapters, &HashMap::new()), Some(2));
    }

    #[test]
    fn auto_selection_falls_back_to_online_adapter_with_ipv4() {
        let adapters = [
            adapter(1, true, ""),
            adapter(2, false, "192.0.2.2"),
            adapter(3, true, "192.0.2.3"),
        ];
        let mut monitor = NetworkMonitor::new();

        assert_eq!(monitor.pick_auto_adapter(&adapters, &HashMap::new()), Some(3));
    }
}
