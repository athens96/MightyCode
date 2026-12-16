"""Provision one dedicated OCI web stack. Default is an offline plan."""
import argparse
import ipaddress
import json
import pathlib
import re
import subprocess


def oci(profile):
    def run(command, **options):
        args = ["oci", "--profile", profile, "--auth", "security_token", "--output", "json", *command.split()]
        for name, value in options.items():
            args.append("--" + name.replace("_", "-"))
            if name == "wait_for_state" and value == "UNASSIGNED":
                args.extend(["AVAILABLE", "--wait-for-state"])
            if value is not True:
                args.append(value if isinstance(value, str) else json.dumps(value))
        raw = subprocess.check_output(args, text=True)
        return json.loads(raw)["data"]
    return run


def ingress(admin):
    network = ipaddress.IPv4Network(admin)
    if network.prefixlen != 32:
        raise ValueError("Give the SSH administrator's IPv4 address as a /32")
    return [
        {"source": str(network) if port == 22 else "0.0.0.0/0", "protocol": "6",
         "tcpOptions": {"destinationPortRange": {"min": port, "max": port}}}
        for port in [22, 80, 443]
    ]


def deploy(call, args):
    compartment = args.compartment
    tags = {"MightyWeb": args.name}
    rules = ingress(args.admin)

    def resource(kind, suffix, params, *, lookup=None, action="create", ready="AVAILABLE"):
        name = f"{args.name}-{suffix}"
        found = [row for row in call(kind + " list", compartment_id=compartment, all=True, **(lookup or {}))
                 if row["display-name"] == name and row.get("lifecycle-state") not in ("TERMINATED", "TERMINATING")]
        if found:
            row = found[0]
            if len(found) > 1 or (row.get("freeform-tags") or {}).get("MightyWeb") != args.name:
                raise RuntimeError("Ambiguous or unowned resource: " + name)
            if row.get("lifecycle-state") not in ({"ASSIGNED", "AVAILABLE", "UNASSIGNED"} if suffix == "ip" else {ready}):
                raise RuntimeError("Wait for or inspect the existing resource: " + name)
            return row
        return call(kind + " " + action, compartment_id=compartment, display_name=name, freeform_tags=tags,
                    wait_for_state=ready, **params())

    vcn = resource("network vcn", "vcn", lambda: {"cidr_blocks": ["10.90.0.0/16"]})
    within = {"vcn_id": vcn["id"]}
    gateway = resource("network internet-gateway", "igw", lambda: dict(within, is_enabled="true"), lookup=within)
    routes = [{"destination": "0.0.0.0/0", "destinationType": "CIDR_BLOCK", "networkEntityId": gateway["id"]}]
    route = resource("network route-table", "route", lambda: dict(within, route_rules=routes), lookup=within)
    security = resource("network security-list", "security", lambda: dict(
        within, ingress_security_rules=rules, egress_security_rules=[{"protocol": "all", "destination": "0.0.0.0/0"}]),
        lookup=within)
    actual = security["ingress-security-rules"]
    ports = [(r["source"], r["protocol"], r["tcp-options"]["destination-port-range"]) for r in actual]
    expected = [(r["source"], r["protocol"], r["tcpOptions"]["destinationPortRange"]) for r in rules]
    if sorted(ports, key=str) != sorted(expected, key=str):
        raise RuntimeError("Security list changed, inspect ingress rules before deploying")
    subnet = resource("network subnet", "subnet", lambda: dict(
        within, cidr_block="10.90.0.0/24", route_table_id=route["id"], security_list_ids=[security["id"]]), lookup=within)
    if subnet["security-list-ids"] != [security["id"]] or subnet["route-table-id"] != route["id"]:
        raise RuntimeError("Unexpected subnet routes or security list")

    def vm():
        shape = "VM.Standard.A1.Flex"
        images = call("compute image list", compartment_id=compartment, operating_system="Canonical Ubuntu",
                      operating_system_version="24.04", shape=shape, sort_by="TIMECREATED", sort_order="DESC", limit=1)
        return dict(availability_domain=args.ad, image_id=images[0]["id"], shape=shape,
                    shape_config={"ocpus": 1, "memoryInGBs": 6}, subnet_id=subnet["id"],
                    assign_public_ip="false", ssh_authorized_keys_file=str(args.public_key))

    instance = resource("compute instance", "vm", vm, action="launch", ready="RUNNING")
    vnic = next(row for row in call("compute instance list-vnics", instance_id=instance["id"])
                if row["is-primary"] and row["subnet-id"] == subnet["id"])
    private = next(row["id"] for row in call("network private-ip list", vnic_id=vnic["id"]) if row["is-primary"])
    ip = resource("network public-ip", "ip", lambda: {"lifetime": "RESERVED"},
                  lookup={"scope": "REGION", "lifetime": "RESERVED"}, ready="UNASSIGNED")
    if ip.get("private-ip-id") not in (None, private):
        raise RuntimeError("Reserved IP belongs to another instance")
    if not ip.get("private-ip-id"):
        call("network public-ip update", public_ip_id=ip["id"], private_ip_id=private, wait_for_state="ASSIGNED")
    return ip["ip-address"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", default="DEFAULT")
    parser.add_argument("--name", required=True)
    parser.add_argument("--compartment", required=True)
    parser.add_argument("--ad", required=True)
    parser.add_argument("--admin", required=True)
    parser.add_argument("--public-key", required=True, type=pathlib.Path)
    parser.add_argument("--apply", action="store_true")
    options = parser.parse_args()
    if not re.fullmatch(r"mc-web-[a-z0-9-]{1,24}", options.name):
        parser.error("Use a dedicated mc-web-... prefix")
    if not options.public_key.name.endswith(".pub") or not options.public_key.is_file():
        parser.error("Provide an existing .pub SSH public key")
    print("Ubuntu 24.04 / VM.Standard.A1.Flex / 1 OCPU / 6 GB / reserved IP")
    print(json.dumps(ingress(options.admin)))
    if options.apply:
        print("DNS A", deploy(oci(options.profile), options))
    else:
        print("Plan only. No cloud requests made.")
