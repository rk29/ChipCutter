@project @setups @lifecycle
Feature: Setup and Operation Lifecycle Parity Across Surfaces
  As a CNC Machinist
  I want adding, duplicating, removing, reordering, and renaming setups and managing operations to enforce identical work offset, carryover, rest machining, validation, and Undo rules across desktop, command-line, and automation interfaces
  So that every shop-floor setup and operation list stays consistent and free of duplicate offsets or stale toolpaths regardless of how I edit a job

  @ignore
  Scenario: Adding a new clamping setup allocates the next unused work offset without duplicating existing offsets
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a second 3-axis setup with rectangular-box stock
    When I add a new clamping setup to the project
    Then the project contains 3 setups
    And every setup in the project has a distinct work offset

  @ignore
  Scenario: Duplicating an existing setup allocates an unused work offset and marks copied operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I duplicate the primary setup
    Then the project contains 2 setups
    And every setup in the project has a distinct work offset
    And every operation in the duplicated setup is flagged out of date

  @ignore
  Scenario: Removing an upstream setup clears downstream stock carryover references and flags downstream operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I remove the upstream setup from the project
    Then the project contains 1 setup
    And the remaining setup has no upstream stock carryover reference
    And every operation in the remaining setup is flagged out of date

  @ignore
  Scenario: Renaming a setup updates its displayed title without flagging generated operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I rename the active setup to a valid non-blank setup title
    Then the active setup displays the updated setup title
    And the facing operation remains up to date

  @ignore
  Scenario Outline: Applying a <lifecycle_change> change to an upstream roughing operation flags the downstream rest machining operation out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And baseline toolpaths have been generated for the setup
    When I apply the <lifecycle_change> lifecycle action to the upstream roughing operation
    Then the downstream rest machining operation is flagged out of date

    Examples:
      | lifecycle_change    |
      | reorder-after-rest  |
      | suppress-operation  |
      | duplicate-operation |
      | remove-operation    |

  @ignore
  Scenario Outline: Submitting an invalid <fault> setup lifecycle request leaves the project unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I submit an invalid <fault> setup lifecycle request
    Then the setup lifecycle request is rejected with a <fault> error
    And the project setup list remains unchanged

    Examples:
      | fault                     |
      | blank-setup-name          |
      | out-of-range-setup-index  |
      | removing-last-setup       |

  @ignore
  Scenario: Undoing a setup duplication restores the original single-setup project
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the primary setup has been duplicated
    When I invoke Undo
    Then the project contains 1 setup
    And the active setup contains 1 operation

  @ignore
  Scenario: Undoing an operation suppression restores the operation to active status
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation has been suppressed
    When I invoke Undo
    Then the facing operation is active rather than suppressed
