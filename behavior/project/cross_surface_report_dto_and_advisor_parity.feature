@project
Feature: Cross-Surface Report Schema Parity, Advisor Scope Parity, and Desktop Safety Gates
  As a CNC Machinist
  I want machinability auto-fix severity scope, canonical JSON report schemas, desktop backplot error tallies, active-machine multi-part invariant checks, and batch G-code export safety gates to behave identically across all ChipCutter interfaces
  So that automation pipelines and desktop operators receive consistent diagnostics and protection

  Scenario: Machinability auto-fix in critical-only mode skips warning-only findings across surfaces
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a pocket operation with warning-only machinability findings
    When I run machinability auto-fix with critical-only scope
    Then the advisor auto-fix report applies 0 fixes
    And the advisor auto-fix report records remaining warning findings

  Scenario: Machinability auto-fix in all-severities mode applies warning fixes across surfaces
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a pocket operation with warning-only machinability findings
    When I run machinability auto-fix with all-severities scope
    Then the advisor auto-fix report applies at least 1 fix

  Scenario Outline: Canonical <report> JSON output conforms to the shared report schema across surfaces
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I emit canonical <report> JSON output on the active surface
    Then the emitted <report> JSON deserializes into the canonical report schema

    Examples:
      | report              |
      | generate-report     |
      | cl-export-bundle    |
      | build-summary       |
      | advisor-fix-report  |
      | verify-gcode-report |
      | project-sim-report  |

  Scenario: Desktop G-code backplot simulation tallies critical collision diagnostics
    Given a standalone G-code program containing a rapid plunge into stock
    When I run desktop G-code backplot simulation
    Then the desktop backplot report tallies at least 1 simulation error diagnostic

  Scenario: Desktop project invariant validation checks active machine travel limits across multi-part setups
    Given a multi-part desktop project exceeding the active machine travel envelope
    When I trigger desktop Validate Project Invariants
    Then desktop project validation reports a machine travel limit diagnostic

  Scenario: Desktop batch G-code export blocks setups with critical simulation errors
    Given a desktop project with a critical simulation collision diagnostic
    When I attempt desktop Export All Setups without safety override
    Then desktop batch export is blocked by the simulation safety gate

  Scenario: Desktop batch G-code export warns on unverified setups and proceeds with explicit override
    Given a desktop project with generated toolpaths and no completed simulation
    When I request desktop Export All Setups with unverified-export override confirmed
    Then desktop batch export emits G-code files after recording the unverified warning
