//! JSON Schema (Draft 2020-12) for `hoplet.toml` v2 (`hoplet config schema`).

use serde_json::{Value, json};

/// Returns the JSON Schema for `hoplet.toml` v2, suitable for Taplo / VS Code `#:schema`.
pub fn json_schema_v2() -> Value {
    let memory_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "high": { "type": ["string", "integer"], "description": "Soft memory throttle threshold (cgroup v2 memory.high), e.g. \"384M\"." },
            "max": { "type": ["string", "integer"], "description": "Hard memory limit (cgroup v2 memory.max), e.g. \"512M\"." }
        }
    });

    let runtime_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "shm_size": { "type": ["string", "integer"], "description": "Size of /dev/shm, e.g. \"256M\"." },
            "ulimits": { "type": "object", "additionalProperties": { "type": "string" } },
            "cap_add": { "type": "array", "items": { "type": "string" } },
            "read_only": { "type": "boolean" },
            "tmpfs": { "type": "array", "items": { "type": "string" } },
            "user": { "type": "string" },
            "stop_signal": { "type": "string" },
            "stop_timeout": { "type": ["string", "integer"] },
            "init": { "type": "boolean" }
        }
    });

    let static_schema = json!({
        "type": "object",
        "required": ["output"],
        "properties": {
            "output": { "type": "string" },
            "spa": { "type": "boolean", "default": false },
            "headers": { "type": "object" },
            "redirects": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["from", "to"],
                    "properties": {
                        "from": { "type": "string" },
                        "to": { "type": "string" },
                        "status": { "type": "integer", "default": 301 }
                    }
                }
            }
        }
    });

    let service_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "source": {
                "oneOf": [
                    { "type": "string" },
                    {
                        "type": "object",
                        "properties": {
                            "url": { "type": "string" },
                            "branch": { "type": "string" }
                        },
                        "required": ["url"]
                    }
                ]
            },
            "git": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": { "type": "string" },
                    "branch": { "type": "string" }
                }
            },
            "image": { "type": "string" },
            "from": { "type": "string", "description": "Reuse another service's image." },
            "framework": { "type": "string" },
            "kind": { "type": "string", "enum": ["server", "static"] },
            "build_type": { "type": "string", "enum": ["auto", "dockerfile", "railpack", "spa", "compose"] },
            "build": { "type": "string" },
            "start": { "type": "string" },
            "release": { "type": "string" },
            "dockerfile": { "type": "string" },
            "compose_path": { "type": "string" },
            "compose_service": { "type": "string" },
            "build_where": { "type": "string", "enum": ["auto", "local", "remote"] },
            "port": { "type": "integer", "minimum": 1, "maximum": 65535 },
            "domains": { "type": "array", "items": { "type": "string" } },
            "health": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "grace": { "type": ["string", "integer"] }
                }
            },
            "memory": memory_schema,
            "cpu": { "type": "number", "exclusiveMinimum": 0 },
            "volumes": { "type": "array", "items": { "type": "string" } },
            "sleep_after": { "type": ["string", "integer"] },
            "static": static_schema,
            "env": { "type": "object", "additionalProperties": { "type": "string" } },
            "build_env": { "type": "object", "additionalProperties": { "type": "string" } },
            "runtime": runtime_schema,
            "placement": {
                "type": "object",
                "description": "Machines this service is pinned to. Omit to use this server.",
                "additionalProperties": false,
                "properties": {
                    "build": { "type": "string", "minLength": 1, "description": "Machine that builds the image." },
                    "run": { "type": "string", "minLength": 1, "description": "Machine that runs the service." }
                }
            }
        }
    });

    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://raw.githubusercontent.com/hoplet-org/hoplet/main/docs/public/schema/hoplet.v2.json",
        "title": "Hoplet Project Topology (hoplet.toml v2)",
        "type": "object",
        "required": ["version"],
        "additionalProperties": false,
        "properties": {
            "version": { "type": "integer", "const": 2 },
            "project": {
                "type": "object",
                "required": ["name"],
                "additionalProperties": false,
                "properties": {
                    "name": { "type": "string", "minLength": 1 },
                    "server": { "type": "string" },
                    "node": { "type": "string" }
                }
            },
            "defaults": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "memory": memory_schema,
                    "sleep_after": { "type": ["string", "integer"], "description": "Idle duration before scale-to-zero, or \"off\"." },
                    "build_where": { "type": "string", "enum": ["auto", "local", "remote"] }
                }
            },
            "sync": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "annotate": { "type": "boolean", "default": true }
                }
            },
            "services": {
                "type": "object",
                "additionalProperties": service_schema
            },
            "databases": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "required": ["engine"],
                    "additionalProperties": false,
                    "properties": {
                        "engine": { "type": "string", "enum": ["postgres", "mysql", "mariadb", "redis", "mongodb"] },
                        "version": { "type": "string" },
                        "memory": memory_schema,
                        "backups": {
                            "type": "object",
                            "properties": {
                                "schedule": { "type": "string", "description": "hourly, daily, weekly, or a gap like 6h or 2d (minimum 1h)" },
                                "keep": { "type": "integer", "minimum": 1 }
                            }
                        }
                    }
                }
            },
            "previews": {
                "type": "object",
                "required": ["domain"],
                "additionalProperties": false,
                "properties": {
                    "domain": { "type": "string" },
                    "tls_mode": { "enum": ["auto", "internal", "off", "tailscale"] },
                    "access": { "enum": ["public", "lan", "tailscale"] },
                    "services": { "type": "array", "items": { "type": "string" } },
                    "auto": { "type": "boolean" },
                    "sleep_after": { "type": ["string", "integer"] },
                    "ttl": { "type": ["string", "integer"] },
                    "memory": memory_schema,
                    "env": { "type": "object", "additionalProperties": { "type": "string" } }
                }
            }
        }
    })
}
