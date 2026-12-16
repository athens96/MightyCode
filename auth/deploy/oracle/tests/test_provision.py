import argparse
import importlib.util
import pathlib
import unittest

spec = importlib.util.spec_from_file_location("provision", pathlib.Path(__file__).parents[1] / "provision.py")
provision = importlib.util.module_from_spec(spec)
spec.loader.exec_module(provision)


class Provision(unittest.TestCase):
    def setUp(self):
        self.args = argparse.Namespace(name="mc-web-test", compartment="test", ad="test-ad", admin="192.0.2.1/32", public_key="ssh.pub")
        self.resources = {}
        self.writes = 0

    def call(self, command, **params):
        kind, action = command.rsplit(" ", 1)
        if command == "compute image list":
            return [{"id": "image"}]
        if command == "compute instance list-vnics":
            return [{"is-primary": True, "id": "vnic", "subnet-id": "network subnet"}]
        if command == "network private-ip list":
            return [{"is-primary": True, "id": "private"}]
        if action == "list":
            return [self.resources[kind]] if kind in self.resources else []
        self.writes += 1
        if action == "update":
            self.resources[kind].update({"private-ip-id": params["private_ip_id"], "lifecycle-state": "ASSIGNED"})
            return
        row = {k.replace("_", "-"): v for k, v in params.items()}
        row.update({"id": kind, "ip-address": "192.0.2.15", "lifecycle-state": params["wait_for_state"]})
        if kind == "network security-list":
            row["ingress-security-rules"] = [
                dict(source=r["source"], protocol=r["protocol"], **{"tcp-options": {
                    "destination-port-range": r["tcpOptions"]["destinationPortRange"]}}) for r in params["ingress_security_rules"]]
        self.resources[kind] = row
        return row

    def test_second_apply_is_read_only_and_refuses_to_take_over_an_ip(self):
        self.assertEqual(provision.deploy(self.call, self.args), "192.0.2.15")
        self.assertEqual(self.writes, 8)
        self.assertEqual(provision.deploy(self.call, self.args), "192.0.2.15")
        self.assertEqual(self.writes, 8)
        self.resources["network public-ip"]["private-ip-id"] = "different"
        with self.assertRaises(RuntimeError):
            provision.deploy(self.call, self.args)
        self.assertEqual(self.writes, 8)

    def test_rejects_public_ssh_and_unowned_vcn(self):
        with self.assertRaises(ValueError):
            provision.ingress("0.0.0.0/0")
        provision.deploy(self.call, self.args)
        self.resources["network vcn"]["freeform-tags"] = {}
        with self.assertRaises(RuntimeError):
            provision.deploy(self.call, self.args)
