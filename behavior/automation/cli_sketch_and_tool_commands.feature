@automation
Feature: Command-Line 2D Sketch Authoring, Cutter Geometry Library, and Cutting Preset Calculations
  As a CNC Machinist
  I want to author and edit 2D sketches, manage project and global cutter libraries, author cutting presets, and run speeds-and-feeds calculations from the command-line
  So that automated 2D programming and shop tool-crib scripting produce verifiable terminal and JSON outputs

  Scenario: Command-line sketch creation and primitive authoring rebuild closed regions
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a setup-anchored 2D sketch via the command-line
    And I author geometric primitives in the setup-anchored sketch via the command-line
    Then the command-line sketch inspection reports at least 3 entities, 1 closed region, and 4 bolt holes

  Scenario: Command-line sketch move-entity translates an authored sketch entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And an editable setup-anchored 2D sketch with a rectangle entity exists
    When I move the rectangle sketch entity via the command-line
    Then the rectangle sketch entity persists its translated position

  Scenario: Command-line sketch set-construction toggles construction state on an entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And an editable setup-anchored 2D sketch with a rectangle entity exists
    When I enable construction state on the rectangle sketch entity via the command-line
    Then the rectangle sketch entity is marked as construction geometry

  Scenario: Command-line sketch remove-entity deletes an authored sketch entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And an editable setup-anchored 2D sketch with a rectangle entity exists
    When I remove the rectangle sketch entity via the command-line
    Then the rectangle sketch entity is absent from the editable 2D sketch

  Scenario: Command-line sketch feature extraction returns aligned 2D features
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    When I extract 2D machining features from an aligned setup-anchored sketch via the command-line
    Then the command-line feature extraction JSON reports aligned true with at least 1 extracted feature

  Scenario: Command-line sketch authoring rejects invalid primitive parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit invalid 2D sketch polygon and bolt-circle parameters via the command-line
    Then every invalid command-line sketch request exits non-zero with a non-empty diagnostic message

  Scenario: Command-line sketch feature extraction rejects side-face sketches misaligned with the spindle axis
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I extract features from a vertical side-face sketch via the command-line
    Then the command-line feature extraction exits non-zero
    And the command-line feature extraction reports error kind sketch-not-aligned-with-setup-z

  Scenario: Command-line tool library adds a specialty dovetail cutter to the project
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a dovetail specialty cutter to the project tool library via the command-line
    Then the project tool library contains the added dovetail specialty cutter

  Scenario: Command-line tool library edits persisted cutter dimensions and flute count
    Given a variable "cutter_dia" with an arbitrary value between 4.0 and 10.0
    And a variable "flute_count" with an arbitrary integer between 2 and 6
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a flat-endmill cutter exists in the project tool library
    When I edit the project flat-endmill cutter to diameter $cutter_dia mm and $flute_count flutes via the command-line
    Then the project flat-endmill cutter persists diameter $cutter_dia mm and $flute_count flutes

  Scenario: Command-line global tool library adds a custom cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a custom flat-endmill cutter to the global tool library via the command-line
    Then the global tool library lists the custom flat-endmill cutter

  Scenario: Command-line global tool library filters preferred cutters for a machine
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom flat-endmill cutter exists in the global tool library
    When I list preferred global cutters for carvera-air via the command-line
    Then the global tool library JSON reports at least 1 preferred cutter

  Scenario: Command-line global tool library duplicates an existing cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom flat-endmill cutter exists in the global tool library
    When I duplicate the custom global flat-endmill cutter via the command-line
    Then the global tool library contains the duplicated cutter

  Scenario: Command-line global tool library removes an existing cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom flat-endmill cutter exists in the global tool library
    When I remove the custom flat-endmill cutter from the global tool library via the command-line
    Then the custom flat-endmill cutter is absent from the global tool library

  Scenario: Command-line tool library rejects unknown cutter types and duplicate tool IDs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an unknown cutter type and a duplicate tool ID via the command-line
    Then both invalid command-line tool requests exit non-zero with non-empty error messages

  Scenario: Command-line cutting preset add saves a manual preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add a manual cutting preset via the command-line
    Then the project cutter contains the manual cutting preset

  Scenario: Command-line cutting preset add derives a material-based preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I derive a material cutting preset via the command-line
    Then the project cutter contains the derived cutting preset

  Scenario: Command-line cutting preset add overwrites an existing preset
    Given a variable "target_rpm" with an arbitrary integer between 8000 and 18000
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a manual cutting preset exists on the project cutter
    When I overwrite the manual cutting preset with $target_rpm RPM via the command-line
    Then the manual cutting preset persists $target_rpm RPM

  Scenario: Command-line cutting preset delete removes an existing preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a derived cutting preset exists on the project cutter
    When I delete the derived cutting preset via the command-line
    Then the derived cutting preset is absent from the project cutter

  Scenario: Command-line speeds-and-feeds calculator applies radial chip thinning when stepover is narrow
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line chip-thinning calculations at narrow and wide radial engagements
    Then the command-line calculator JSON reports a boosted chip-thinning multiplier at narrow engagement
    And the command-line calculator JSON reports unity multiplier at wide engagement

  Scenario: Command-line speeds-and-feeds calculator rejects invalid cutting parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line speeds-and-feeds calculations with conflicting or zero cutting parameters
    Then every invalid command-line calculator request exits non-zero with a non-empty error message

  Scenario: Command-line preset matching resolves cutting presets for workpiece materials
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I match tool cutting presets for project and exotic materials via the command-line
    Then command-line preset matching returns non-empty human output
    And command-line preset matching returns a resolved or derived preset object

  Scenario: Command-line Fusion library import converts cutters and cutting presets
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I import a Fusion JSON tool library via the command-line
    Then the imported ChipCutter tool library persists 2 cutters and 2 cutting presets
