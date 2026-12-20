"""Unit tests for tools/ci/mutate-stability-contracts.py."""
import importlib.util
from pathlib import Path
from types import SimpleNamespace
import unittest

spec = importlib.util.spec_from_file_location(
    "mutate_contracts", Path(__file__).with_name("mutate-stability-contracts.py")
)
mutator = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mutator)
contracts = mutator.load_contracts()


def _clean_baseline_output():
    return "\n".join(
        f"src/{module}.antt: 20 declaration(s) admitted, 0 rejected, 0 with holes"
        for _, module, *_ in contracts.CONTRACTS
    )


class MutateStabilityContractsTests(unittest.TestCase):
    def test_all_configured_mutations_match_unique_target_in_repo(self):
        project = contracts.ROOT / contracts.PROJECT
        for mutation in mutator.MUTATIONS:
            with self.subTest(mutation=mutation.name):
                text = (project / mutation.rel_path).read_text(encoding="utf-8")
                self.assertEqual(text.count(mutation.old), 1)
                self.assertNotEqual(mutation.old, mutation.new)

    def test_verify_accepts_semantic_rejection_of_intended_theorems(self):
        mutation = mutator.MUTATIONS[0]
        output = "\n".join([
            "src/Clock.antt:102:1: TypeMismatch: in `cat3_frozen_clock_positive`: expected 0, found 1",
            "src/Clock.antt:108:1: DependsOnUnadmitted: 1 declaration that depends on `inv_c3f_time_frozen`, which was rejected, was not checked: cat3_frozen_cannot_trigger_timer_dependent_work",
            "src/Clock.antt: 42 declaration(s) admitted, 3 rejected, 0 with holes",
        ])
        self.assertEqual(mutator.verify_mutation_rejection(mutation, 1, output), 3)

    def test_verify_rejects_surviving_mutant(self):
        mutation = mutator.MUTATIONS[0]
        with self.assertRaisesRegex(ValueError, "mutant survived"):
            mutator.verify_mutation_rejection(mutation, 0, _clean_baseline_output())

    def test_verify_rejects_tool_or_exit_code_other_than_one(self):
        mutation = mutator.MUTATIONS[0]
        with self.assertRaisesRegex(ValueError, "expected AnTT refusal exit 1"):
            mutator.verify_mutation_rejection(mutation, 125, "docker: Cannot connect")

    def test_verify_rejects_syntax_or_scope_errors(self):
        mutation = mutator.MUTATIONS[0]
        for err in (
            "src/Clock.antt:10:1: Parse: unexpected token\nsrc/Clock.antt: 0 declaration(s) admitted, 1 rejected, 0 with holes",
            "src/Clock.antt:10:1: Scope: unknown name\nsrc/Clock.antt: 0 declaration(s) admitted, 1 rejected, 0 with holes",
        ):
            with self.subTest(err=err.splitlines()[0]):
                with self.assertRaisesRegex(ValueError, "syntax/scope/tool error"):
                    mutator.verify_mutation_rejection(mutation, 1, err)

    def test_verify_rejects_when_intended_theorem_not_refused(self):
        mutation = mutator.MUTATIONS[0]
        output = "\n".join([
            "src/Clock.antt:90:1: TypeMismatch: in `unrelated_helper`: mismatch",
            "src/Clock.antt: 44 declaration(s) admitted, 1 rejected, 0 with holes",
        ])
        with self.assertRaisesRegex(ValueError, "intended theorem"):
            mutator.verify_mutation_rejection(mutation, 1, output)

    def test_run_suite_aborts_if_baseline_fails(self):
        calls = []

        def failing_runner(project):
            calls.append(project)
            return SimpleNamespace(returncode=1, stdout="src/Clock.antt: 0 declaration(s) admitted, 1 rejected, 0 with holes")

        with self.assertRaisesRegex(ValueError, "baseline check failed"):
            mutator.run_suite(names=["clock-frozen-advances-time"], runner=failing_runner, contracts=contracts)
        self.assertEqual(len(calls), 1)

    def test_run_suite_checks_baseline_then_isolated_mutation(self):
        seen_projects = []

        def fake_runner(project):
            seen_projects.append(project)
            if len(seen_projects) == 1:
                return SimpleNamespace(returncode=0, stdout=_clean_baseline_output())
            return SimpleNamespace(
                returncode=1,
                stdout="\n".join([
                    "src/Clock.antt:102:1: TypeMismatch: in `cat3_frozen_clock_positive`: mismatch",
                    "src/Clock.antt:108:1: DependsOnUnadmitted: cat3_frozen_cannot_trigger_timer_dependent_work",
                    "src/Clock.antt: 42 declaration(s) admitted, 3 rejected, 0 with holes",
                ]),
            )

        results = mutator.run_suite(
            names=["clock-frozen-advances-time"], runner=fake_runner, contracts=contracts
        )
        self.assertEqual(len(seen_projects), 2)
        self.assertNotEqual(seen_projects[0], seen_projects[1])
        self.assertEqual(results[0][0], "clock-frozen-advances-time")
        self.assertEqual(results[0][2], 3)


if __name__ == "__main__":
    unittest.main()
