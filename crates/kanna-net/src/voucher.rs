use crate::log::{sign, verify, DOMAIN};
use crate::{canonical, is_key, Refused, SecretKey};
use serde_json::{json, Value};

pub fn issue(secret: &SecretKey, vm: &str, account: &str, task: &str, devices: &[String], expires: u64) -> Value {
    let body = json!({ "domain": format!("{DOMAIN}/voucher"), "vm": vm, "account": account, "task": task, "devices": devices, "expires": expires });
    let signature = sign(secret, &canonical(&body));
    json!({ "body": body, "signature": signature })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Voucher {
    pub vm: String,
    pub account: String,
    pub task: String,
    pub devices: Vec<String>,
    pub expires: u64,
}

pub fn check(voucher: &Value, pinned: &str, now: u64) -> Result<Voucher, Refused> {
    let body = &voucher["body"];
    verify(pinned, voucher["signature"].as_str().unwrap_or_default(), &canonical(body))?;
    let bad = || Refused::new("bad_voucher");
    if body["domain"] != format!("{DOMAIN}/voucher").as_str() {
        return Err(bad());
    }
    let account = body["account"].as_str().filter(|account| !account.is_empty()).ok_or_else(bad)?;
    let vm = body["vm"].as_str().filter(|key| is_key(key)).ok_or_else(bad)?;
    let task = body["task"].as_str().filter(|task| !task.is_empty()).ok_or_else(bad)?;
    let devices = match &body["devices"] {
        Value::Null => vec![],
        devices => devices.as_array().ok_or_else(bad)?.iter().map(|d| d.as_str().filter(|key| is_key(key) && *key != vm).map(String::from).ok_or_else(bad)).collect::<Result<Vec<_>, _>>()?,
    };
    let expires = body["expires"].as_u64().ok_or_else(bad)?;
    if expires <= now {
        return Err(Refused::new("voucher_expired"));
    }
    Ok(Voucher { vm: vm.to_string(), account: account.to_string(), task: task.to_string(), devices, expires })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voucher_speaks_for_one_vm_and_task_until_it_expires_and_only_from_the_pinned_key() {
        let cloud = SecretKey::generate();
        let pinned = cloud.public().to_string();
        let vm = SecretKey::generate().public().to_string();
        let mac = SecretKey::generate().public().to_string();
        let voucher = issue(&cloud, &vm, "acct-1", "task-0000beef", std::slice::from_ref(&mac), 100);
        assert_eq!(check(&voucher, &pinned, 99).unwrap(), Voucher { vm: vm.clone(), account: "acct-1".into(), task: "task-0000beef".into(), devices: vec![mac.clone()], expires: 100 });
        assert_eq!(check(&voucher, &pinned, 100).unwrap_err().code, "voucher_expired");
        assert_eq!(check(&voucher, &SecretKey::generate().public().to_string(), 0).unwrap_err().code, "bad_signature", "another key's voucher isn't Cloud's");
        let mut other = voucher.clone();
        other["body"]["task"] = json!("task-0000dead");
        assert_eq!(check(&other, &pinned, 0).unwrap_err().code, "bad_signature", "a voucher can't be changed to name another task");
        let mut other = voucher.clone();
        other["body"]["account"] = json!("acct-2");
        assert_eq!(check(&other, &pinned, 0).unwrap_err().code, "bad_signature", "nor another account");
        let mut other = voucher.clone();
        other["body"]["devices"] = json!([mac, vm]);
        assert_eq!(check(&other, &pinned, 0).unwrap_err().code, "bad_signature", "nor speak for another device");
        let vm_as_device = issue(&cloud, &vm, "acct-1", "task-0000beef", std::slice::from_ref(&vm), 100);
        assert_eq!(check(&vm_as_device, &pinned, 0).unwrap_err().code, "bad_voucher", "a VM is never one of the devices it serves");
    }
}
