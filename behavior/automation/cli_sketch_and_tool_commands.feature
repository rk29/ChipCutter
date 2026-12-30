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
    When I perform move on the rectangle sketch entity via the command-line
    Then the command-line sketch move change persists on the rectangle entity

  Scenario: Command-line sketch set-construction toggles construction state on an entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And an editable setup-anchored 2D sketch with a rectangle entity exists
    When I perform set-construction on the rectangle sketch entity via the command-line
    Then the command-line sketch set-construction change persists on the rectangle entity

  Scenario: Command-line sketch remove-entity deletes an authored sketch entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And an editable setup-anchored 2D sketch with a rectangle entity exists
    When I perform remove on the rectangle sketch entity via the command-line
    Then the command-line sketch remove change persists on the rectangle entity

  Scenario: Command-line sketch feature extraction returns aligned 2D features
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    When I extract 2D machining features from an aligned setup-anchored sketch via the command-line
    Then the command-line feature extraction JSON reports aligned true with at least 1 extracted feature

  Scenario: Command-line sketch authoring rejects invalid primitive parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit invalid sketch command-line parameters
    Then every invalid sketch command-line request exits non-zero with a diagnostic message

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
    When I run global tool library add via the command-line
    Then the command-line global tool library confirms add

  Scenario: Command-line global tool library filters preferred cutters for a machine
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom flat-endmill cutter exists in the global tool library
    When I run global tool library list-preferred via the command-line
    Then the command-line global tool library confirms list-preferred

  Scenario: Command-line global tool library duplicates an existing cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom flat-endmill cutter exists in the global tool library
    When I run global tool library duplicate via the command-line
    Then the command-line global tool library confirms duplicate

  Scenario: Command-line global tool library removes an existing cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom flat-endmill cutter exists in the global tool library
    When I run global tool library remove via the command-line
    Then the command-line global tool library confirms remove

  Scenario: Command-line tool library rejects unknown cutter types and duplicate tool IDs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit invalid tools command-line parameters
    Then every invalid tools command-line request exits non-zero with a diagnostic message

  Scenario: Command-line cutting preset add saves a manual preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run cutting preset add-manual via the command-line
    Then the project cutter confirms cutting preset add-manual

  Scenario: Command-line cutting preset add derives a material-based preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run cutting preset derive-material via the command-line
    Then the project cutter confirms cutting preset derive-material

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
    When I run cutting preset delete-derived via the command-line
    Then the project cutter confirms cutting preset delete-derived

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
    When I submit invalid calculator command-line parameters
    Then every invalid calculator command-line request exits non-zero with a diagnostic message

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
