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

  Scenario: Enabling stock carryover on Setup 2 warns on dirty upstream toolpaths
    Given an open desktop workspace
    And the workspace contains a multi-setup project with an imported 3D solid model
    When I enable stock carryover from Setup 1 on Setup 2
    Then Setup 2 links carryover to Setup 1
    And the Setup Inspector displays a dirty-upstream warning

  Scenario: Inspecting Pure-2D stock views renders sheet thickness and Pure-2D anchor controls
    Given an open desktop workspace
    And the workspace contains a Pure-2D project with no 3D solid model
    When I inspect Pure-2D raw stock views in the Setup Inspector
    Then Pure-2D stock displays Sheet Thickness and Pure-2D Anchor controls

  Scenario: Undoing stock carryover on Setup 2 reverts Setup 2 to independent raw stock
    Given an open desktop workspace
    And the workspace contains a multi-setup project with an imported 3D solid model
    And stock carryover from Setup 1 has been enabled on Setup 2
    When I invoke undo
    Then Setup 2 reverts to independent raw stock with no carryover link

  Scenario: Resetting stale target bodies in the Setup Inspector restores all part bodies
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I reset stale target bodies in the Setup Inspector
    Then the setup targets all part bodies

  Scenario: Migrating a legacy project pose copies it to the active setup
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I migrate the legacy project pose to the active setup
    Then the active setup receives the migrated non-identity model transform

  Scenario: Clearing a legacy project pose zeroes the project-level model rotation
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I clear the legacy project pose in the Setup Inspector
    Then the project-level model rotation is zeroed

  Scenario: Applying quick model pose presets in the Setup Inspector updates setup placement
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I apply quick model pose presets in the Setup Inspector
    Then all 5 quick model pose presets apply to the active setup

  Scenario: Switching the WCS work offset slot and flipping or clocking Model XYZ updates the setup work offset
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I switch the WCS slot to G55 and adjust Model XYZ orientation
    Then the setup work offset slot becomes G55
    And Model XYZ flips and clocking apply

  Scenario: Configuring Select Z and X orientation mode flips axes, clocks X, and clears auto reference
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I configure Select Z and X Axes orientation mode in the Setup Inspector
    Then Select Z/X Axes orientation flips both axes and clocks X by 90 degrees
    And the Select Z and X Axes reference clears to Auto

  Scenario: Configuring Select XY Plane orientation mode and Fine Z Rotation updates WCS orientation
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I switch WCS orientation to Select XY Plane and set Fine Z Rotation to 15 degrees
    Then Select XY Plane orientation is active with spindle and clocking toggled
    And Setup WCS Fine Z Rotation is 15 degrees

  Scenario: Resetting Setup WCS Fine Z Rotation restores 0 degrees
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    And Setup WCS Fine Z Rotation has been set to 15 degrees
    When I reset Setup WCS Fine Z Rotation to 0 degrees
    Then Setup WCS Fine Z Rotation is 0 degrees

  Scenario Outline: Switching WCS origin source to <source> in the Setup Inspector updates its datum controls
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I switch WCS origin source to <source> in the Setup Inspector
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
    When I configure the <fixture> fixture family in the Setup Inspector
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

  Scenario: Toggling fixture visibility and rapid auto-avoidance updates setup fixture display settings
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I toggle fixture visibility and rapid auto-avoidance in the Setup Inspector
    Then fixture viewport visibility is toggled from its initial state
    And rapid fixture auto-avoidance is toggled from its initial state

  Scenario: Duplicating a workholding fixture in the Setup Inspector appends a copy
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And the setup contains standard workholding fixtures
    When I duplicate a workholding fixture in the Setup Inspector
    Then the setup fixture count increases by 1

  Scenario: Deleting a duplicated workholding fixture in the Setup Inspector removes it
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And the setup contains a duplicated workholding fixture
    When I delete the duplicated workholding fixture in the Setup Inspector
    Then the setup fixture count decreases by 1

  Scenario: Aligning WCS and cylindrical stock on the Setup Rotary tab updates setup alignment
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I align WCS and cylindrical stock on the Setup Rotary tab
    Then Setup Rotary alignment buttons execute

  Scenario: Inspecting the Setup Heights tab displays clearance and retract controls
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I inspect the Setup Heights tab in the Setup Inspector
    Then Setup Heights displays clearance and retract controls

  Scenario: Adding a modular fixture plate, cycling presets, and configuring hole pattern and top Z reference
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I configure an SMW fixture plate preset, hole pattern, and Top Z Ref
    Then the modular fixture plate is added with all 3 presets exercised
    And the modular fixture plate Hole Pattern and Top Z Ref update

  Scenario: Mounting locating dowel pins and switching reference datum on a modular fixture plate
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has been added to the setup
    When I mount 2 dowel pins and switch the reference datum pin
    Then the modular fixture plate has 2 locating pins
    And Pin 2 is the active reference datum pin

  Scenario: Snapping an invalid locating pin on a modular fixture plate clears the slot error
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has a locating pin on an invalid checkerboard slot
    When I snap the locating pin to a valid fixture plate hole
    Then the fixture plate slot error banner is absent

  Scenario: Deleting a locating pin from a modular fixture plate removes the pin
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has 2 locating pins
    When I delete Pin 2 from the modular fixture plate
    Then the modular fixture plate has 1 locating pin

  Scenario: Mounting, rotating, and snapping bolt-down clamps on a modular fixture plate
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has been added to the setup
    When I mount 2 bolt-down clamps with rotation and snap adjustments
    Then the modular fixture plate has 2 bolt-down clamps
    And the clamp yaw rotation and grid snap apply

  Scenario: Deleting a bolt-down clamp from a modular fixture plate removes the clamp
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has 2 bolt-down clamps
    When I delete Clamp 2 from the modular fixture plate
    Then the modular fixture plate has 1 bolt-down clamp

  Scenario: Excluding a part model in the Setup Inspector marks it excluded
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I exclude beta_cover from the setup in the Setup Inspector
    Then the Setup Inspector renders the Excluded badge
    And beta_cover is marked excluded in the setup

  Scenario: Re-including an excluded part model in the Setup Inspector restores full inclusion
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    And beta_cover has been excluded from the setup
    When I re-include beta_cover in the Setup Inspector
    Then all setup part models are marked included

  Scenario: Arranging multiple parts in XY separates part origins
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I click Arrange Parts in XY in the Setup Inspector
    Then XY arrangement separates part origins clear of each other

  Scenario: Activating Move placement gizmo mode enables translate mode on the active part
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I activate Move placement gizmo mode in the Setup Inspector
    Then the part placement gizmo is currently enabled in translate mode

  Scenario: Activating Rotate placement gizmo mode enables rotate mode on the active part
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I activate Rotate placement gizmo mode in the Setup Inspector
    Then the part placement gizmo is currently enabled in rotate mode

  Scenario: Disabling an active multi-part placement gizmo turns the gizmo off
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    And the Move part placement gizmo is active in the Setup Inspector
    When I click Off for the part placement gizmo in the Setup Inspector
    Then the part placement gizmo is currently inactive

  Scenario: Applying per-part orientation presets in the Setup Inspector transforms the active part
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I apply all 4 per-part orientation presets in the Setup Inspector
    Then all 4 per-part orientation presets apply to the active part

  Scenario: Resetting part placement in the Setup Inspector restores identity transform
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    And per-part orientation presets have been applied to the active part
    When I click Reset Part Placement in the Setup Inspector
    Then the active part placement transform is identity
