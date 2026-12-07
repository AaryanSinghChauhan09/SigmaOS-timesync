use sigmaos_timesync::{CorrectionPolicy, ServerPool, TimeSyncManager};
use std::path::PathBuf;
use std::process;

fn state_path() -> PathBuf {
    dirs::state_dir()
        .map(|p| p.join("sigmaos/timesync.json"))
        .unwrap_or_else(|| PathBuf::from("/var/lib/sigmaos/timesync.json"))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: {} <command> [args]", args[0]);
        eprintln!("Commands:");
        eprintln!("  status                  Show sync status");
        eprintln!("  servers                 List configured servers");
        eprintln!("  add-server <host> [pool] Add a server (primary|secondary|fallback)");
        eprintln!("  remove-server <host>    Remove a server");
        eprintln!("  sync <host> <offset_ms> Record a sync result");
        eprintln!("  fail <host>             Record a sync failure");
        eprintln!("  set-interval <secs>     Set poll interval");
        eprintln!("  set-timezone <name>     Set IANA timezone");
        eprintln!("  set-policy <step|slew>  Set correction policy");
        eprintln!("  enable | disable        Enable/disable service");
        eprintln!("  path                    Show state path");
        process::exit(1);
    }

    let mut manager = match TimeSyncManager::new(state_path()) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Failed to initialize timesync: {}", e);
            process::exit(1);
        }
    };

    match args[1].as_str() {
        "status" => {
            println!("TimeSync Status:");
            println!("  Enabled: {}", manager.state.enabled);
            println!("  Timezone: {}", manager.state.timezone);
            println!("  Poll interval: {}s", manager.state.poll_interval_secs);
            println!("  Policy: {:?}", manager.state.policy);
            println!("  Servers: {}", manager.state.servers.len());
            if let Some(avg) = manager.state.average_offset_ms() {
                println!("  Avg |offset|: {}ms", avg);
            }
            if let Some(ev) = manager.state.last_sync_event() {
                println!(
                    "  Last sync: {} via {} (offset {}ms, corrected: {})",
                    ev.at, ev.server, ev.offset_ms, ev.corrected
                );
            } else {
                println!("  Last sync: never");
            }
        }
        "servers" => {
            for s in manager.list_servers() {
                println!(
                    "  {} [{}] enabled={} udp={} nts={} syncs={} fails={} offset={:?}",
                    s.host,
                    match s.pool {
                        ServerPool::Primary => "primary",
                        ServerPool::Secondary => "secondary",
                        ServerPool::Fallback => "fallback",
                    },
                    s.enabled,
                    s.supports_udp,
                    s.supports_nts,
                    s.sync_count,
                    s.failure_count,
                    s.last_offset_ms
                );
            }
        }
        "add-server" => {
            if args.len() < 3 {
                eprintln!("Usage: {} add-server <host> [pool]", args[0]);
                process::exit(1);
            }
            let pool = match args.get(3).map(|s| s.as_str()) {
                Some("secondary") => ServerPool::Secondary,
                Some("fallback") => ServerPool::Fallback,
                _ => ServerPool::Primary,
            };
            manager.add_server(args[2].clone(), pool)?;
            manager.save()?;
            println!("Server '{}' added", args[2]);
        }
        "remove-server" => {
            if args.len() < 3 {
                eprintln!("Usage: {} remove-server <host>", args[0]);
                process::exit(1);
            }
            if manager.remove_server(&args[2])? {
                manager.save()?;
                println!("Server '{}' removed", args[2]);
            } else {
                eprintln!("Server not found");
                process::exit(1);
            }
        }
        "sync" => {
            if args.len() < 4 {
                eprintln!("Usage: {} sync <host> <offset_ms>", args[0]);
                process::exit(1);
            }
            let offset: i64 = args[3].parse()?;
            manager.record_sync(&args[2], offset);
            manager.save()?;
            println!("Sync recorded for {}", args[2]);
        }
        "fail" => {
            if args.len() < 3 {
                eprintln!("Usage: {} fail <host>", args[0]);
                process::exit(1);
            }
            manager.state.record_failure(&args[2]);
            manager.save()?;
            println!("Failure recorded for {}", args[2]);
        }
        "set-interval" => {
            if args.len() < 3 {
                eprintln!("Usage: {} set-interval <secs>", args[0]);
                process::exit(1);
            }
            let secs: u64 = args[2].parse()?;
            manager.set_poll_interval(secs);
            manager.save()?;
            println!("Poll interval set to {}s", secs);
        }
        "set-timezone" => {
            if args.len() < 3 {
                eprintln!("Usage: {} set-timezone <name>", args[0]);
                process::exit(1);
            }
            manager.set_timezone(args[2].clone());
            manager.save()?;
            println!("Timezone set to {}", args[2]);
        }
        "set-policy" => {
            if args.len() < 3 {
                eprintln!("Usage: {} set-policy <step|slew>", args[0]);
                process::exit(1);
            }
            let policy = match args[2].as_str() {
                "slew" => CorrectionPolicy::Slew,
                _ => CorrectionPolicy::Step,
            };
            manager.set_policy(policy);
            manager.save()?;
            println!("Policy set");
        }
        "enable" => {
            manager.enable();
            manager.save()?;
            println!("Enabled");
        }
        "disable" => {
            manager.disable();
            manager.save()?;
            println!("Disabled");
        }
        "path" => println!("{}", state_path().display()),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            process::exit(1);
        }
    }
    Ok(())
}
