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

  Scenario: Command-line model add registers a secondary part model in the project manifest
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run secondary part model add via the command-line
    Then the project model list confirms secondary part model add

  Scenario: Command-line model remove removes an existing secondary part model from the project manifest
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary part model exists in the project
    When I run secondary part model remove via the command-line
    Then the project model list confirms secondary part model remove

  Scenario: Command-line setup add creates a secondary setup with G55 WCS slot
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a secondary setup with G55 WCS slot via the command-line
    Then the reloaded project contains the added secondary setup
    And the added secondary setup uses WCS slot G55

  Scenario: Command-line setup set-stock configures fixed-box stock on a secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I run secondary setup set-fixed-box-stock via the command-line
    Then the reloaded project confirms secondary setup set-fixed-box-stock

  Scenario: Command-line setup set-post overrides the secondary setup post-processor to linuxcnc
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I run secondary setup set-post-linuxcnc via the command-line
    Then the reloaded project confirms secondary setup set-post-linuxcnc

  Scenario: Command-line setup duplicate creates a copy of an existing secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I run secondary setup duplicate via the command-line
    Then the reloaded project confirms secondary setup duplicate

  Scenario: Command-line setup remove deletes an existing secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I run secondary setup remove via the command-line
    Then the reloaded project confirms secondary setup remove

  Scenario: Command-line operation select binds a planar pocket face cleanly
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I select the pocket planar face on the operation via the command-line
    And I validate the project
    Then the operation has bound face selections
    And project validation reports zero-errors

  Scenario: Command-line operation suppress marks an active operation suppressed
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I run parity operation suppress via the command-line
    Then the reloaded project confirms parity operation suppress

  Scenario: Command-line operation unsuppress restores a suppressed operation to active
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the primary operation is suppressed
    When I run parity operation unsuppress via the command-line
    Then the reloaded project confirms parity operation unsuppress

  Scenario: Command-line operation duplicate creates a cloned operation in the setup
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I run parity operation duplicate via the command-line
    Then the reloaded project confirms parity operation duplicate

  Scenario: Command-line operation reorder moves a second operation to the first slot
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And a second operation exists in the primary setup
    When I run parity operation reorder-second-first via the command-line
    Then the reloaded project confirms parity operation reorder-second-first

  Scenario: Command-line keepout add creates a shared keep-out region
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I run parity keep-out add via the command-line
    Then the reloaded project confirms parity keep-out add

  Scenario: Command-line keepout edit updates shared keep-out name and clearance
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And a shared keep-out region exists in the project
    When I run parity keep-out edit via the command-line
    Then the reloaded project confirms parity keep-out edit

  Scenario: Command-line keepout link attaches a shared keep-out region to an operation
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And a shared keep-out region exists in the project
    When I run parity keep-out link via the command-line
    Then the reloaded project confirms parity keep-out link

  Scenario: Command-line keepout apply-to-setup applies a shared keep-out with fixture avoidance
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And a shared keep-out region exists in the project
    When I apply the shared keep-out region to the setup via the command-line
    Then the reloaded project confirms parity keep-out link
    And the operation enables fixture avoidance

  Scenario: Command-line tools remove refuses removing an in-use cutter without force
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I attempt to remove the in-use cutter without force via the command-line
    Then the command-line tool removal exits non-zero
    And the in-use cutter remains in the project tool library

  Scenario: Command-line tools remove with force removes an in-use cutter and detaches the operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I force-remove the in-use cutter via the command-line
    Then the cutter is absent from the project tool library
    And the operation tool reference is cleared

  Scenario: Command-line tools edit persists updated cutter name and stickout
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run parity tools edit via the command-line
    Then the reloaded project confirms parity tools edit

  Scenario: Command-line tools duplicate adds a spare cutter copy to the project
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run parity tools duplicate via the command-line
    Then the reloaded project confirms parity tools duplicate

  Scenario: Command-line tools prune-unused removes unreferenced project cutters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And an unused spare cutter exists in the project tool library
    When I run parity tools prune-unused via the command-line
    Then the reloaded project confirms parity tools prune-unused
    And the in-use cutter remains in the project tool library

  Scenario: Command-line tools preset add saves a material-derived cutting preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run parity tools preset-add via the command-line
    Then the reloaded project confirms parity tools preset-add

  Scenario: Command-line tools preset delete removes an existing cutting preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a cutting preset exists on the project cutter
    When I run parity tools preset-delete via the command-line
    Then the reloaded project confirms parity tools preset-delete

  Scenario: Command-line tools sync-from-machine imports machine-preferred cutters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run parity tools sync-machine via the command-line
    Then the reloaded project confirms parity tools sync-machine

  Scenario: Command-line list-posts outputs built-in post-processor entries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run parity catalog or fixture list-posts via the command-line
    Then the command-line confirms parity catalog or fixture list-posts

  Scenario: Command-line posts inspect reports metadata for grbl
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run parity catalog or fixture inspect-grbl via the command-line
    Then the command-line confirms parity catalog or fixture inspect-grbl

  Scenario: Command-line sample part generation writes a STEP model with non-zero bounds
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I generate a built-in sample STEP part via the command-line
    Then the generated sample STEP file imports with at least 1 face
    And the generated sample STEP file has positive bounding dimensions

  Scenario: Command-line workholding add-model attaches a custom STEP fixture model to the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run parity catalog or fixture attach-step-fixture via the command-line
    Then the command-line confirms parity catalog or fixture attach-step-fixture

  Scenario: Command-line workholding remove detaches an attached custom STEP fixture model
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom STEP fixture model is attached to the setup
    When I run parity catalog or fixture remove-step-fixture via the command-line
    Then the command-line confirms parity catalog or fixture remove-step-fixture

  Scenario: Command-line verify-gcode writes a passing JSON report and non-empty stock STL for a valid program
    Given an external G-code file containing a valid multi-pass cutting program
    When I run command-line verify-gcode with JSON report, tool library, and stock STL export
    Then verify-gcode exits 0
    And verify-gcode writes a passing JSON report
    And verify-gcode exports a stock STL with positive triangle count

  Scenario: Command-line verify-gcode exits non-zero under strict mode on a rapid stock crash
    Given an external G-code file containing a rapid traverse plunging into uncut stock
    When I run command-line verify-gcode in strict mode on the rapid-crash program
    Then verify-gcode exits non-zero
    And verify-gcode reports at least 1 critical crash diagnostic

  Scenario: Command-line verify-gcode applies inch unit fallback when a program omits modal unit codes
    Given an external G-code file containing an inch-units cutting program without a unit modal code
    When I run command-line verify-gcode with inch-fallback options
    Then verify-gcode confirms inch-fallback parsing

  Scenario: Command-line verify-gcode parses absolute arc centers with arc-ijk absolute mode
    Given an external G-code file containing an absolute arc-center cutting program
    When I run command-line verify-gcode with abs-arc options
    Then verify-gcode confirms abs-arc parsing

  Scenario: Command-line verify-gcode exits non-zero under strict mode on an undefined tool warning
    Given an external G-code file containing a cutting program referencing an undefined tool number
    When I run command-line verify-gcode in strict mode on the undefined-tool program
    Then verify-gcode exits non-zero
    And verify-gcode reports strict mode active with at least 1 warning diagnostic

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
    Then simulation benchmark passes with timing output
    And simulation benchmark exports a stock STL with positive triangle count

  Scenario: Command-line measure reports bore diameters and center pitch matching the STEP part
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    When I run command-line bore entity measurement on the STEP model
    Then measured bore diameters and center spacing match the generated STEP dimensions within 0.05 mm
