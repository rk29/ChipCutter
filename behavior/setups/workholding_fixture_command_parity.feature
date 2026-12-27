@setups @workholding @fixtures
Feature: Workholding Fixture Command Parity Across Surfaces
  As a CNC Machinist
  I want adding, duplicating, reordering, and removing workholding fixtures to enforce identical chuck synchronization, unique identifiers, dangling-reference cleanup, carryover invalidation, and Undo behavior across desktop, command-line, and automation interfaces
  So that workholding fixtures stay consistent across surfaces and removing a fixture never leaves broken keep-out references or a stale work origin

  @ignore
  Scenario: Adding a 4th-axis rotary fixture synchronizes the setup rotary chuck dimensions across surfaces
    Given a variable "chuck_diameter" with an arbitrary value between 50.0 and 90.0
    And a variable "chuck_length" with an arbitrary value between 35.0 and 75.0 that is not equal to $chuck_diameter
    And a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    When I add a rotary chuck fixture with $chuck_diameter mm chuck diameter and $chuck_length mm chuck length
    Then the active setup contains 1 fixture
    And the setup rotary chuck diameter equals $chuck_diameter mm
    And the setup rotary chuck length equals $chuck_length mm

  @ignore
  Scenario: Adding a second custom model fixture assigns a unique fixture identifier and flags setup operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a first custom model fixture in the active setup
    And baseline toolpaths have been generated for the setup
    When I add another custom model fixture to the active setup
    Then the active setup contains 2 fixtures with distinct identifiers
    And the facing operation is flagged out of date

  @ignore
  Scenario: Removing a referenced fixture prunes operation and shared keep-out references and flags rest and carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a low-profile vise fixture referenced by the roughing operation and a shared keep-out region
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I remove the vise fixture from the upstream setup
    Then the upstream setup contains 0 fixtures
    And the roughing operation has no dangling fixture references
    And the shared keep-out region has no dangling fixture references
    And the roughing operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Removing a fixture plate clears any work origin tied to its locating pin and flags downstream carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a modular fixture plate with a locating pin set as the setup work origin
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I remove the modular fixture plate from the upstream setup
    Then the upstream setup work origin reverts from the removed locating pin to stock box origin
    And every operation in the upstream setup is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Duplicating a fixture inserts the copy directly after the source with a unique identifier and flags operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And two workholding fixtures in the active setup
    And baseline toolpaths have been generated for the setup
    When I duplicate the first workholding fixture in the active setup
    Then the active setup contains 3 fixtures with distinct identifiers
    And the duplicated fixture sits immediately after the first fixture
    And the facing operation is flagged out of date

  @ignore
  Scenario: Reordering a workholding fixture updates fixture order without flagging unrelated setups out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And two distinct workholding fixtures in the active setup
    And an independent second 3-axis setup with a facing operation
    And baseline toolpaths have been generated for all setups
    When I move the second workholding fixture ahead of the first fixture
    Then the moved fixture appears first in the active setup fixture list
    And the operation in the unrelated setup remains up to date

  @ignore
  Scenario Outline: Submitting an invalid <fault> workholding fixture request leaves setup fixtures unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a low-profile vise fixture in the active setup
    When I submit an invalid <fault> workholding fixture request
    Then the workholding fixture request is rejected with a <fault> error
    And the active setup fixture list remains unchanged

    Examples:
      | fault                      |
      | out-of-range-fixture-index |
      | duplicate-fixture-id       |
      | out-of-range-reorder-slot  |
      | blank-fixture-name         |

  @ignore
  Scenario: Undoing removal of a workholding fixture restores the fixture and its keep-out reference
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a low-profile vise fixture linked to a shared keep-out region
    And the vise fixture has been removed from the active setup
    When I invoke Undo
    Then the active setup contains 1 fixture
    And the shared keep-out region references the restored vise fixture
