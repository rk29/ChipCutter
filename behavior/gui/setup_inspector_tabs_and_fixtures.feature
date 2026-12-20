@gui @inspector
Feature: Setup Inspector Tabs, Raw Stock, WCS Orientation, Workholding Catalog, Fixture Plates, and Multi-Part Placements
  As a CNC Machinist
  I want to configure raw stock modes and carryover, work coordinate orientation and origin anchors, standard and catalog workholding fixtures, modular fixture plates with grid-snapped pins and clamps, and multi-part placements directly in the Setup Inspector
  So that every clamping setup, datum, and fixture assembly is accurate and reversible before generating toolpaths

  Scenario Outline: Switching raw stock mode to <mode> in the Setup Inspector persists mode-specific options
    Given an open desktop workspace
    And the workspace contains a multi-setup project with an imported 3D solid model
    When I configure <mode> raw stock mode in the Setup Inspector
    Then the Setup Inspector persists <mode> raw stock configuration with 0 exotic glyphs

    Examples:
      | mode              |
      | fixed-box         |
      | relative-cylinder |
      | fixed-cylinder    |
      | relative-box      |

  Scenario: Enabling stock carryover on Setup 2 warns on dirty upstream toolpaths and Pure-2D stock renders sheet controls
    Given an open desktop workspace
    And the workspace contains a multi-setup project with an imported 3D solid model
    When I enable stock carryover from Setup 1 on Setup 2 and inspect Pure-2D stock views
    Then Setup 2 links carryover with a dirty-upstream warning and Pure-2D stock displays Sheet Thickness and Pure-2D Anchor

  Scenario: Undoing stock carryover on Setup 2 reverts Setup 2 to independent raw stock
    Given an open desktop workspace
    And the workspace contains a multi-setup project with an imported 3D solid model
    And stock carryover from Setup 1 has been enabled on Setup 2
    When I invoke undo
    Then Setup 2 reverts to independent raw stock with no carryover link

  Scenario: Filtering target bodies, migrating legacy pose, and applying quick model pose presets updates the WCS tab
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I reset target bodies, migrate and clear the legacy pose, and apply all 5 quick pose presets
    Then target bodies reset to all, legacy pose migrates and clears, and all 5 quick pose presets apply

  Scenario: Switching the WCS work offset slot and flipping or clocking Model XYZ updates the setup work offset
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I switch the WCS slot to G55 and invert spindle, invert table, and clock Model XYZ
    Then the setup work offset slot becomes G55 and Model XYZ flips and clocking apply

  Scenario: Configuring Select Z and X orientation mode flips axes, clocks X, and clears auto reference
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I switch WCS orientation to Select Z and X Axes and flip, clock, and clear axis references
    Then Select Z and X Axes mode flips both axes, clocks X by 90 degrees, and clears the X reference

  Scenario: Configuring Select XY Plane orientation mode and resetting Fine Z Rotation updates WCS orientation
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I switch WCS orientation to Select XY Plane and edit and reset Fine Z Rotation
    Then Select XY Plane orientation toggles spindle and clocking and Fine Z Rotation resets to 0 degrees

  Scenario Outline: Switching WCS origin source to <source> in the Setup Inspector updates its datum controls
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I switch WCS origin source to <source> in the Setup Inspector and update its datum controls
    Then the Setup Inspector activates <source> WCS origin and applies its <source> datum controls

    Examples:
      | source            |
      | stock-box         |
      | model-box         |
      | cad-feature       |
      | fixture-datum-pin |

  Scenario Outline: Adding and configuring the <fixture> workholding fixture family updates controls and readouts in the Setup Inspector
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I add and configure the <fixture> fixture family in the Setup Inspector
    Then the Setup Inspector renders <fixture> controls and persists <fixture> fixture configuration

    Examples:
      | fixture             |
      | vise                |
      | v-block             |
      | parallels           |
      | block-123           |
      | standard-primitives |
      | rotary-module       |
      | imported-model      |

  Scenario: Toggling fixture visibility, rapid auto-avoidance, and duplicating or deleting fixtures updates the Fixtures tab
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I toggle fixture visibility and rapid auto-avoidance and duplicate and delete fixtures in the Setup Inspector
    Then fixture visibility and rapid avoidance toggle and fixture duplication and deletion update the fixture count

  Scenario: Exercising Setup Inspector Rotary alignment buttons and Heights tab renders expected controls
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I align WCS and cylindrical stock on the Setup Rotary tab and inspect the Setup Heights tab
    Then Setup Rotary alignment buttons execute and Setup Heights displays clearance and retract controls

  Scenario: Adding a modular fixture plate, cycling presets, and configuring hole pattern and top Z reference
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I add an SMW fixture plate, cycle 3 presets, and switch Hole Pattern and Top Z Ref
    Then the modular fixture plate is added, all 3 presets apply, and Hole Pattern and Top Z Ref update

  Scenario: Mounting, snapping, validating, and deleting locating dowel pins and bolt-down clamps on a modular fixture plate
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I mount, snap, and delete dowel pins and bolt-down clamps on a modular fixture plate
    Then locating pins switch reference datum and snap off invalid slots while clamps rotate, snap, and delete

  Scenario: Toggling part inclusion and arranging multiple parts in XY in the Setup Inspector updates setup parts
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I toggle part inclusion and click Arrange Parts in XY in the Setup Inspector
    Then excluding and re-including toggles the Excluded badge and XY arrangement separates part origins by over 10 mm

  Scenario: Cycling 3D placement gizmo modes and per-part orientation presets updates individual part transforms
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I cycle Move, Rotate, and Off placement gizmo modes and apply and reset 4 part orientation presets
    Then all 3 gizmo modes cycle, all 4 orientation presets apply, and Reset restores identity placement
