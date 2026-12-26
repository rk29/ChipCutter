@setups @carryover @rotary @workholding
Feature: Setup Configuration Command Parity Across Surfaces
  As a CNC Machinist
  I want setup stock, work coordinate system, 4th-axis rotary, post-processor, target body, and stock carryover edits to enforce identical validation, carryover invalidation, and Undo behavior across desktop, command-line, and automation interfaces
  So that every multi-setup job stays consistent and downstream flipped setups never cut against stale upstream stock

  @ignore
  Scenario: Updating relative cylindrical stock radial and axial allowances propagates across surfaces
    Given a variable "radial_allowance" with an arbitrary value between 1.5 and 4.5
    And a variable "axial_allowance" with an arbitrary value between 1.5 and 4.5 that is not equal to $radial_allowance
    And a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    When I configure the setup stock as relative cylindrical stock with $radial_allowance mm radial allowance and $axial_allowance mm axial allowance
    Then the setup stock uses relative cylindrical mode with $radial_allowance mm radial allowance
    And the setup stock uses $axial_allowance mm axial allowance

  @ignore
  Scenario: Updating relative box top allowance preserves untouched side allowances
    Given a variable "side_margin" with an arbitrary value between 2.0 and 6.0
    And a variable "top_allowance" with an arbitrary value between 1.0 and 4.0 that is not equal to $side_margin
    And a prismatic-block 3D model
    And a 3-axis setup with relative box stock having $side_margin mm side allowances
    When I update only the setup stock top allowance to $top_allowance mm
    Then the setup stock top allowance equals $top_allowance mm
    And the setup stock side allowances equal $side_margin mm

  @ignore
  Scenario: Switching a rotary setup to simultaneous 4-axis mode applies matching rotary dimensions across surfaces
    Given a variable "chuck_diameter" with an arbitrary value between 50.0 and 90.0
    And a variable "clearance_offset" with an arbitrary value between 4.0 and 12.0
    And a lobed-rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    When I configure the setup for 4-axis simultaneous rotary mode with $chuck_diameter mm chuck diameter and $clearance_offset mm radial clearance
    Then the setup rotary drive mode is 4-axis simultaneous
    And the setup rotary chuck diameter equals $chuck_diameter mm
    And the setup rotary radial clearance equals $clearance_offset mm

  @ignore
  Scenario Outline: Changing an upstream setup <config_change> flags both upstream and downstream carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I change the upstream setup <config_change> configuration
    Then every operation in the upstream setup is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

    Examples:
      | config_change        |
      | stock-allowance      |
      | work-origin          |
      | rotary-configuration |
      | target-bodies        |

  @ignore
  Scenario: Changing the setup post-processor profile preserves up-to-date toolpaths
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I assign a valid alternate post-processor profile to the active setup
    Then the active setup displays the alternate post-processor profile
    And the facing operation remains up to date

  @ignore
  Scenario Outline: Submitting an invalid <fault> setup configuration request leaves the setup unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a 3-axis setup with flipped-180-carryover-box stock
    When I submit an invalid <fault> setup configuration request
    Then the setup configuration request is rejected with a <fault> error
    And the active setup configuration remains unchanged

    Examples:
      | fault                      |
      | self-carryover-link        |
      | cyclic-carryover-link      |
      | missing-fixture-pin-origin |
      | blank-post-profile         |
      | non-finite-stock-transform |

  @ignore
  Scenario: Undoing a setup stock allowance update restores the previous stock allowance
    Given a variable "initial_allowance" with an arbitrary value between 1.5 and 3.5
    And a variable "updated_allowance" with an arbitrary value between 4.0 and 7.0
    And a prismatic-block 3D model
    And a 3-axis setup with relative box stock having $initial_allowance mm top allowance
    And the setup stock top allowance has been updated to $updated_allowance mm
    When I invoke Undo
    Then the setup stock top allowance equals $initial_allowance mm
