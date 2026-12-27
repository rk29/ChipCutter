@project @machine @materials
Feature: Project Properties, Material Presets, and Machine Swap Command Parity
  As a CNC Machinist
  I want updating project properties, changing display units, applying matching workpiece material presets, and swapping target machines to enforce identical rotary post preservation, sketch expression evaluation, V-Carve clearing updates, rest and carryover invalidation, and Undo behavior across desktop, command-line, and automation interfaces
  So that project-level configuration changes stay synchronized across surfaces and never corrupt 4th-axis setups or leave stale machining toolpaths

  @ignore
  Scenario: Updating project properties with setup synchronization preserves a 4th-axis rotary post profile and synchronizes rotary chuck dimensions
    Given a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    When I update project properties to a rotary-capable machine with setup synchronization enabled
    Then the active project uses the updated rotary-capable machine profile
    And the 4th-axis rotary setup retains a 4th-axis rotary post-processor profile
    And the 4th-axis rotary setup chuck dimensions match the updated machine profile

  @ignore
  Scenario: Updating project properties without setup synchronization preserves existing setup post-processor profiles
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the setup uses a custom post-processor profile override
    When I update project properties to an alternate machine with setup synchronization disabled
    Then the active project uses the updated alternate machine profile
    And the setup retains its custom post-processor profile override

  @ignore
  Scenario: Switching project display units re-evaluates parametric sketch expressions and flags sketch-driven operations out of date
    Given a pure-2D project with a parametric sketch driven by unit-aware expressions
    And a 2d-contour operation cutting the parametric sketch
    And baseline toolpaths have been generated for the setup
    When I switch the project display units from millimeter to inch
    Then the project display units equal inch
    And the parametric sketch expressions evaluate consistently under inch display units
    And the contour operation is flagged out of date

  @ignore
  Scenario: Applying matching workpiece material presets updates primary and V-Carve clearing operations and flags rest and carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a V-Carve engraving operation with a V-bit cutter and flat clearing cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I switch the workpiece material to aluminum-6061 and apply matching material presets
    Then the project workpiece material equals aluminum-6061
    And the roughing pocket operation uses an aluminum-6061 cutting preset
    And the V-Carve clearing cutter uses an aluminum-6061 cutting preset
    And the roughing pocket operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Swapping the target machine remaps primary and V-Carve clearing cutters, prunes unused cutters, and flags rest and carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a V-Carve engraving operation with a V-bit cutter and flat clearing cutter
    And an unused ball-nose cutter in the project tool library
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I swap the project machine to an alternate target machine with unused cutter pruning enabled
    Then the active project uses the alternate target machine profile
    And the roughing pocket and V-Carve clearing cutters reference the target machine cutters
    And the unused ball-nose cutter is removed from the project tool library
    And the roughing pocket operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario Outline: Submitting an invalid <fault> project property or machine swap request leaves project configuration unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid <fault> project property or machine swap request
    Then the project property or machine swap request is rejected with a <fault> error
    And the project properties and machine profile remain unchanged

    Examples:
      | fault                           |
      | blank-project-name              |
      | unknown-machine-profile         |
      | unknown-display-unit            |
      | invalid-swap-target-machine     |
      | unknown-swap-replacement-cutter |

  @ignore
  Scenario: Undoing a target machine swap restores the previous machine profile, cutters, and operation assignments
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the project machine has been swapped to an alternate target machine
    When I invoke Undo
    Then the active project uses the original machine profile
    And the pocket operation uses its original embedded cutter
