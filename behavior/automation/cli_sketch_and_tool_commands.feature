@automation
Feature: Command-Line 2D Sketch Authoring, Cutter Geometry Library, and Cutting Preset Calculations
  As a CNC Machinist
  I want to author and edit 2D sketches, manage project and global cutter libraries, author cutting presets, and run speeds-and-feeds calculations from the command-line
  So that automated 2D programming and shop tool-crib scripting produce verifiable terminal and JSON outputs

  Scenario: Command-line sketch creation and primitive authoring rebuild closed regions
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a setup-anchored 2D sketch and add rectangle, circle, and bolt-circle entities via the command-line
    Then the command-line sketch inspection reports at least 3 entities, 1 closed region, and 4 bolt holes

  Scenario: Command-line sketch move-entity translates an authored sketch entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a setup-anchored 2D sketch sk_edit with rectangle entity e_rect_1 exists
    When I move sketch entity e_rect_1 via the command-line
    Then sketch entity e_rect_1 persists its translated position

  Scenario: Command-line sketch set-construction toggles construction state on an entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a setup-anchored 2D sketch sk_edit with rectangle entity e_rect_1 exists
    When I enable construction state on sketch entity e_rect_1 via the command-line
    Then sketch entity e_rect_1 is marked as construction geometry

  Scenario: Command-line sketch remove-entity deletes an authored sketch entity
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a setup-anchored 2D sketch sk_edit with rectangle entity e_rect_1 exists
    When I remove sketch entity e_rect_1 via the command-line
    Then sketch entity e_rect_1 is absent from sketch sk_edit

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
    And the command-line feature extraction reports error kind sketch_not_aligned_with_setup_z

  Scenario: Command-line tool library adds a specialty dovetail cutter to the project
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a dovetail specialty cutter to the project tool library via the command-line
    Then the project tool library contains cutter t_dove_r2

  Scenario: Command-line tool library edits persisted cutter dimensions and flute count
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And flat cutter t_flat_r2 exists in the project tool library
    When I edit project cutter t_flat_r2 via the command-line
    Then project cutter t_flat_r2 persists diameter 7.5 mm and 4 flutes

  Scenario: Command-line global tool library adds a custom cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add cutter g_flat_1 to the global tool library via the command-line
    Then the global tool library lists cutter g_flat_1

  Scenario: Command-line global tool library filters preferred cutters for a machine
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And cutter g_flat_1 exists in the global tool library
    When I list preferred global cutters for carvera-air via the command-line
    Then the global tool library JSON reports at least 1 preferred cutter

  Scenario: Command-line global tool library duplicates an existing cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And cutter g_flat_1 exists in the global tool library
    When I duplicate global cutter g_flat_1 via the command-line
    Then the global tool library contains the duplicated cutter

  Scenario: Command-line global tool library removes an existing cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And cutter g_flat_1 exists in the global tool library
    When I remove cutter g_flat_1 from the global tool library via the command-line
    Then cutter g_flat_1 is absent from the global tool library

  Scenario: Command-line tool library rejects unknown cutter types and duplicate tool IDs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an unknown cutter type and a duplicate tool ID via the command-line
    Then both invalid command-line tool requests exit non-zero with non-empty error messages

  Scenario: Command-line cutting preset add saves a manual preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add manual cutting preset al_manual_sfm via the command-line
    Then the project cutter contains cutting preset al_manual_sfm

  Scenario: Command-line cutting preset add derives a material-based preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I derive cutting preset al_derived_ovr via the command-line
    Then the project cutter contains cutting preset al_derived_ovr

  Scenario: Command-line cutting preset add overwrites an existing preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And manual preset al_manual_sfm exists on the project cutter
    When I overwrite cutting preset al_manual_sfm with 10500 RPM via the command-line
    Then cutting preset al_manual_sfm persists 10500 RPM

  Scenario: Command-line cutting preset delete removes an existing preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And derived preset al_derived_ovr exists on the project cutter
    When I delete cutting preset al_derived_ovr via the command-line
    Then cutting preset al_derived_ovr is absent from the project cutter

  Scenario: Command-line speeds-and-feeds calculator applies radial chip thinning when stepover is narrow
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line speeds-and-feeds calculations at narrow and wide radial engagements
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
