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

  Scenario: Command-line sketch editing persists entity moves, construction toggles, and removals
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    When I move, toggle construction state on, and remove an authored sketch entity via the command-line
    Then the command-line sketch edit responses confirm the updated entity position, construction toggle, and removed entity ID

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
    Then the command-line feature extraction exits non-zero and reports error kind sketch_not_aligned_with_setup_z

  Scenario: Command-line tool library adds and edits standard and specialty cutters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add and edit standard and specialty cutters in the project tool library via the command-line
    Then the command-line tool inspection confirms persisted cutter dimensions, flute count, and spindle settings

  Scenario: Command-line global tool library supports add, duplicate, preferred filter, and remove
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I manage a global tool library via command-line add, list, and remove commands
    Then the global tool library JSON reports preferred tools and removes the temporary cutter

  Scenario: Command-line tool library rejects unknown cutter types and duplicate tool IDs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an unknown cutter type and a duplicate tool ID via the command-line
    Then both invalid command-line tool requests exit non-zero with non-empty error messages

  Scenario: Command-line cutting preset management saves, overwrites, and deletes manual and derived presets
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add, overwrite, and delete manual and material-derived cutting presets via the command-line
    Then the command-line preset JSON confirms saved manual and derived presets and the deleted preset ID

  Scenario: Command-line speeds-and-feeds calculator applies radial chip thinning when stepover is narrow
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line speeds-and-feeds calculations at narrow and wide radial engagements
    Then the command-line calculator JSON reports a boosted chip-thinning multiplier at narrow engagement and unity at wide engagement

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
    Then command-line preset matching returns non-empty human output and a resolved or derived preset object

  Scenario: Command-line Fusion library import converts cutters and cutting presets
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I import a Fusion JSON tool library via the command-line
    Then the imported ChipCutter tool library persists 2 cutters and 2 cutting presets
