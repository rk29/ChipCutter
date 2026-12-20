@automation
Feature: Full Command-Line Subcommand Parity for Projects, Setups, Operations, Tools, Workholding, and Verification
  As a CNC Machinist
  I want every command-line project, setup, operation, keep-out, tool library, fixture, sample generation, G-code verification, benchmarking, and measurement command to behave consistently and persist
  So that headless shop automation and scripted builds have full feature parity with interactive workflows

  Scenario: Command-line machine swap persists target machine ID after save and reload
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I swap the project machine to carvera-air via the command-line
    And I save the project file to disk and reload it
    Then the reloaded project persists the swapped machine ID carvera-air
    And reloading the saved project preserves the configured state identically

  Scenario: Command-line model add and remove updates the project model manifest
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add and remove a secondary part model via the command-line
    Then the secondary part model is listed after adding and absent after removal

  Scenario: Command-line setup create, edit, and delete persists WCS and stock fields
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create, configure, and clean up a secondary setup via the command-line
    Then the added setup persists its G55 WCS slot, fixed-box stock, and linuxcnc post override while the duplicated setup is removed

  Scenario: Command-line operation lifecycle edits, reorders, and toggles suppression
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I select faces, toggle suppression, and reorder a duplicated operation via the command-line
    And I validate the project
    Then the operation has bound selections, is unsuppressed, and places the duplicated operation first
    And project validation reports zero-errors

  Scenario: Command-line keep-out management links and applies a shared keep-out region to a setup
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I create, edit, and apply a shared keep-out region via the command-line
    Then the operation links the shared keep-out ID and enables fixture avoidance

  Scenario: Command-line tools remove refuses removing an in-use cutter without force
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I attempt to remove the in-use cutter without force via the command-line
    Then removing the in-use cutter without force exits non-zero and retains the cutter

  Scenario: Command-line tools remove with force removes an in-use cutter and detaches the operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I force-remove the in-use cutter via the command-line
    Then the forced removal deletes the cutter and clears the operation tool reference

  Scenario: Command-line tool edit, duplicate, and prune-unused update project tool counts
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I edit, duplicate, and prune unused tools via the command-line
    Then the edited tool name and stickout persist and unused duplicates are pruned

  Scenario: Command-line cutting preset management and machine tool sync update project tools
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add and delete a cutting preset and sync machine tools via the command-line
    Then the cutting preset is added then deleted and syncing machine tools increases the project tool count

  Scenario: Command-line post-processor listing and inspection outputs built-in post IDs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I list built-in post-processors and inspect grbl via the command-line
    Then the post-processor catalog lists built-in entries and grbl inspection reports post ID grbl

  Scenario: Command-line sample part generation writes a STEP model with non-zero bounds
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I generate a built-in sample STEP part via the command-line
    Then the generated sample STEP file imports with at least 1 face and positive bounding dimensions

  Scenario: Command-line structured JSON fixture attachment and removal updates setup fixtures
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attach, list, and remove a custom STEP fixture model via the command-line
    Then the custom STEP fixture ID is listed after attachment and absent after removal

  Scenario: Command-line verify-gcode writes a passing JSON report and non-empty stock STL for a valid program
    Given an external G-code file containing a valid multi-pass cutting program
    When I run command-line verify-gcode with JSON report, tool library, and stock STL export
    Then verify-gcode exits 0, writes a passing JSON report, and exports a stock STL with positive triangle count

  Scenario: Command-line verify-gcode exits non-zero under strict mode on a rapid stock crash
    Given an external G-code file containing a rapid traverse plunging into uncut stock
    When I run command-line verify-gcode in strict mode on the rapid-crash program
    Then verify-gcode exits non-zero and reports at least 1 critical crash diagnostic

  Scenario: Command-line verify-gcode applies inch unit fallback when a program omits modal unit codes
    Given an external G-code file containing an inch-units cutting program without a unit modal code
    When I run command-line verify-gcode with inch unit fallback
    Then verify-gcode reports initial_units as inches

  Scenario: Command-line verify-gcode parses absolute arc centers with arc-ijk absolute mode
    Given an external G-code file containing an absolute arc-center cutting program
    When I run command-line verify-gcode with absolute arc-center mode
    Then verify-gcode reports passed true for the absolute-arc program

  Scenario: Command-line verify-gcode exits non-zero under strict mode on an undefined tool warning
    Given an external G-code file containing a cutting program referencing an undefined tool number
    When I run command-line verify-gcode in strict mode on the undefined-tool program
    Then verify-gcode exits non-zero with strict mode active and at least 1 warning diagnostic

  Scenario: Command-line validate with generation reports zero errors
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line validate with generation enabled
    Then project validation reports zero-errors
    And command-line validate JSON reports passed true with 0 errors

  Scenario: Command-line simulate benchmark exports a non-empty stock STL mesh
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line simulation benchmark with stock STL export
    Then simulation benchmark passes with timing output and exports a stock STL with positive triangle count

  Scenario: Command-line measure reports bore diameters and center pitch matching the STEP part
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    When I run command-line bore entity measurement on the STEP model
    Then measured bore diameters and center spacing match the generated STEP dimensions within 0.05 mm
