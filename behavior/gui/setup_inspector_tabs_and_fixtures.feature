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
    When I perform WCS action reset-target-bodies in the Setup Inspector
    Then the Setup Inspector confirms WCS action reset-target-bodies

  Scenario: Migrating a legacy project pose copies it to the active setup
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I perform WCS action migrate-legacy-pose in the Setup Inspector
    Then the Setup Inspector confirms WCS action migrate-legacy-pose

  Scenario: Clearing a legacy project pose zeroes the project-level model rotation
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I perform WCS action clear-legacy-pose in the Setup Inspector
    Then the Setup Inspector confirms WCS action clear-legacy-pose

  Scenario: Applying quick model pose presets in the Setup Inspector updates setup placement
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I perform WCS action apply-quick-pose-presets in the Setup Inspector
    Then the Setup Inspector confirms WCS action apply-quick-pose-presets

  Scenario: Switching the WCS work offset slot and flipping or clocking Model XYZ updates the setup work offset
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I perform WCS action switch-g55-model-xyz in the Setup Inspector
    Then the Setup Inspector confirms WCS action switch-g55-model-xyz

  Scenario: Configuring Select Z and X orientation mode flips axes, clocks X, and clears auto reference
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I perform WCS action configure-select-zx in the Setup Inspector
    Then the Setup Inspector confirms WCS action configure-select-zx

  Scenario: Configuring Select XY Plane orientation mode and Fine Z Rotation updates WCS orientation
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I perform WCS action configure-select-xy-fine-rot in the Setup Inspector
    Then the Setup Inspector confirms WCS action configure-select-xy-fine-rot

  Scenario: Resetting Setup WCS Fine Z Rotation restores 0 degrees
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    And Setup WCS Fine Z Rotation has been set to 15 degrees
    When I perform WCS action reset-fine-rot in the Setup Inspector
    Then the Setup Inspector confirms WCS action reset-fine-rot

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
    When I perform setup fixture action toggle-display-and-avoidance in the Setup Inspector
    Then the Setup Inspector confirms setup fixture action toggle-display-and-avoidance

  Scenario: Duplicating a workholding fixture in the Setup Inspector appends a copy
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And the setup contains standard workholding fixtures
    When I perform setup fixture action duplicate-fixture in the Setup Inspector
    Then the Setup Inspector confirms setup fixture action duplicate-fixture

  Scenario: Deleting a duplicated workholding fixture in the Setup Inspector removes it
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And the setup contains a duplicated workholding fixture
    When I perform setup fixture action delete-duplicated-fixture in the Setup Inspector
    Then the Setup Inspector confirms setup fixture action delete-duplicated-fixture

  Scenario: Aligning WCS and cylindrical stock on the Setup Rotary tab updates setup alignment
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I perform setup fixture action align-rotary-tab in the Setup Inspector
    Then the Setup Inspector confirms setup fixture action align-rotary-tab

  Scenario: Inspecting the Setup Heights tab displays clearance and retract controls
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I perform setup fixture action inspect-heights-tab in the Setup Inspector
    Then the Setup Inspector confirms setup fixture action inspect-heights-tab

  Scenario: Adding a modular fixture plate, cycling presets, and configuring hole pattern and top Z reference
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I perform modular fixture plate action configure-presets-and-grid
    Then the modular fixture plate confirms configure-presets-and-grid

  Scenario: Mounting locating dowel pins and switching reference datum on a modular fixture plate
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has been added to the setup
    When I perform modular fixture plate action mount-pins-and-datum
    Then the modular fixture plate confirms mount-pins-and-datum

  Scenario: Snapping an invalid locating pin on a modular fixture plate clears the slot error
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has a locating pin on an invalid checkerboard slot
    When I perform modular fixture plate action snap-invalid-pin
    Then the modular fixture plate confirms snap-invalid-pin

  Scenario: Deleting a locating pin from a modular fixture plate removes the pin
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has 2 locating pins
    When I perform modular fixture plate action delete-pin-2
    Then the modular fixture plate confirms delete-pin-2

  Scenario: Mounting, rotating, and snapping bolt-down clamps on a modular fixture plate
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has been added to the setup
    When I perform modular fixture plate action mount-rotate-snap-clamps
    Then the modular fixture plate confirms mount-rotate-snap-clamps

  Scenario: Deleting a bolt-down clamp from a modular fixture plate removes the clamp
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    And an SMW modular fixture plate has 2 bolt-down clamps
    When I perform modular fixture plate action delete-clamp-2
    Then the modular fixture plate confirms delete-clamp-2

  Scenario: Excluding a part model in the Setup Inspector marks it excluded
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I perform multi-part placement action exclude-beta in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action exclude-beta

  Scenario: Re-including an excluded part model in the Setup Inspector restores full inclusion
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    And beta_cover has been excluded from the setup
    When I perform multi-part placement action reinclude-beta in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action reinclude-beta

  Scenario: Arranging multiple parts in XY separates part origins
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I perform multi-part placement action arrange-xy in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action arrange-xy

  Scenario: Activating Move placement gizmo mode enables translate mode on the active part
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I perform multi-part placement action gizmo-move in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action gizmo-move

  Scenario: Activating Rotate placement gizmo mode enables rotate mode on the active part
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I perform multi-part placement action gizmo-rotate in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action gizmo-rotate

  Scenario: Disabling an active multi-part placement gizmo turns the gizmo off
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    And the Move part placement gizmo is active in the Setup Inspector
    When I perform multi-part placement action gizmo-off in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action gizmo-off

  Scenario: Applying per-part orientation presets in the Setup Inspector transforms the active part
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I perform multi-part placement action apply-orientation-presets in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action apply-orientation-presets

  Scenario: Resetting part placement in the Setup Inspector restores identity transform
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    And per-part orientation presets have been applied to the active part
    When I perform multi-part placement action reset-placement in the Setup Inspector
    Then the Setup Inspector confirms multi-part placement action reset-placement
