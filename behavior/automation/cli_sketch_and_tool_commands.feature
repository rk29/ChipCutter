@automation
Feature: Command-Line 2D Sketch Authoring, Cutter Geometry Library, and Cutting Preset Calculations
  As a CNC Machinist
  I want to author and edit 2D sketches, build and modify every cutter geometry class in project and global libraries, manage manual and material-derived cutting presets, and calculate speeds and feeds from the command-line
  So that automated 2D programming and shop tool-crib scripting work reliably with clear human-readable and structured outputs

  Scenario: Command-line 2D sketch creation, primitive authoring, editing, rebuilding, and feature extraction persist accurately
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    When I create setup-anchored and planar-face 2D sketches via the command-line
    And I add parametric rectangle, circle, slot, polygon, polyline, bolt-circle, and text entities to the sketch via the command-line
    And I move, reorder, toggle construction state, remove an entity, rebuild, list, inspect, and extract features from the sketch in human-readable and structured-json output
    Then every command-line sketch entity, region rebuild, and extracted feature matches the authored 2D geometry

  Scenario: Command-line 2D sketch authoring rejects invalid parameters and spindle-misaligned feature extraction
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit invalid 2D sketch authoring inputs and extract features from a side-face sketch misaligned with the setup spindle axis via the command-line
    Then command-line sketch validation rejects every invalid input and reports the spindle-axis misalignment clearly

  Scenario: Command-line tool library creation and editing supports every standard and specialty cutter geometry in project and global libraries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add and edit every cutter geometry type across project and global tool libraries in human-readable and structured-json output
    Then every added and edited cutter persists with accurate dimensions, flute counts, spindle direction, and coolant settings while invalid cutter types are rejected

  Scenario: Command-line cutting preset authoring, speeds-and-feeds calculation, preset matching, and Fusion library import report consistent parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I author and delete manual and material-derived cutting presets via the command-line
    And I calculate speeds and feeds with radial chip thinning, match tool presets across materials, and import a Fusion tool library in human-readable and structured-json output
    Then command-line cutting presets, speeds-and-feeds calculations, material matches, and imported Fusion tools agree with expected shop physics and reject invalid parameters
