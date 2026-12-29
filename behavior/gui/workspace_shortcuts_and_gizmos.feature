@workspace
Feature: Desktop Workspace Panes, Backplot Inspector, Shortcuts, Welcome Screen, Gizmos, and Viewport Overlays
  As a CNC Machinist
  I want simulation playback, G-code preview, diagnostics filtering, Backplot Inspector overrides, Command Palette and keyboard shortcuts, Welcome sample launching, 3D part transform gizmos, Keep-Out Inspector edits, and viewport overlays to behave deterministically and reversibly
  So that I can inspect simulations, navigate the workspace quickly, and position parts and holding tabs interactively without surprises

  @gui
  Scenario Outline: Exercising the <pane> workspace pane renders ASCII UI and updates pane state
    Given an open desktop workspace
    And a workspace project with generated toolpaths, simulation results, posted G-code, and diagnostic messages
    When I exercise the <pane> workspace pane
    Then the <pane> workspace pane renders with 0 exotic glyphs and satisfies its <pane> state checks

    Examples:
      | pane                |
      | simulation-timeline |
      | gcode-preview       |
      | diagnostics-log     |

  @gui
  Scenario: Overriding tool and stock settings in the Backplot Inspector re-verifies the external G-code program
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I re-verify the Backplot Inspector with overridden tool and stock settings
    Then the Backplot Inspector renders with 0 exotic glyphs and produces an updated verification report

  @gui
  Scenario: Exiting Backplot Mode returns to CAM project mode without mutating the open project
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I exit Backplot Mode
    Then the workspace returns to CAM project mode with the original project name and dirty flag unchanged

  @gui
  Scenario: Opening the Command Palette, Shortcuts Cheatsheet, and About dialogs maintains stable layout across 10 frames
    Given an open desktop workspace
    When I open the Command Palette, Shortcuts Cheatsheet, and About dialogs
    Then all three help and command dialogs stay within 1 px drift across 10 frames with 0 exotic glyphs

  @gui
  Scenario: Executing a Command Palette operation action adds a 2D Pocket operation to the active setup
    Given an open desktop workspace
    When I execute the Add 2D Pocket action from the Command Palette
    Then the active setup operation count increases by 1

  @gui
  Scenario: Top menus and global shortcuts toggle Settings and Shortcuts Cheatsheet dialogs
    Given an open desktop workspace
    When I toggle the Settings and Shortcuts Cheatsheet global shortcuts from the menu bar
    Then the File and Edit menus render with 0 exotic glyphs
    And both global shortcuts open their dialogs

  @gui
  Scenario: Global Ctrl+Z keyboard shortcut undoes a Command Palette operation edit
    Given an open desktop workspace
    And a 2D Pocket operation has been added via the Command Palette
    When I invoke undo via Ctrl+Z
    Then the active setup operation count matches the pre-add baseline

  @gui
  Scenario: Global Ctrl+Y keyboard shortcut redoes an undone Command Palette operation edit
    Given an open desktop workspace
    And a 2D Pocket operation has been added via the Command Palette
    And the added operation has been undone via Ctrl+Z
    When I invoke redo via Ctrl+Y
    Then the active setup operation count includes the re-applied operation

  @gui
  Scenario: Pressing Escape while Command Palette is open during Measure mode closes the palette and preserves Measure mode
    Given an open desktop workspace
    And the Command Palette is open during Measure mode
    When I press Escape to cancel the active overlay
    Then the Command Palette is closed
    And the active viewport pick mode remains Measure

  @gui
  Scenario: Pressing Escape during Measure mode with no open modal resets viewport pick mode to InspectEntity
    Given an open desktop workspace
    And Measure pick mode is active with no open modal
    When I press Escape to cancel the active overlay
    Then the active viewport pick mode resets to InspectEntity

  @gui
  Scenario: Welcome screen opens a built-in sample project into the first workspace tab, tracks recent projects, and fits the 3D viewport camera
    Given a freshly launched desktop workspace with no open project tabs
    When I launch a built-in sample project from the main-window Welcome screen
    Then launching a built-in sample from the Welcome screen creates 1 workspace tab with a loaded project, records it in recent projects, and fits the 3D viewport camera

  @gui
  Scenario: Dragging the 3D part transform gizmo with grid snapping quantizes translation to the snap grid
    Given an open desktop workspace
    And a workspace project containing a placed part and a reusable keep-out region
    When I drag the 3D part transform gizmo with grid snapping
    Then the placed part X translation advances by a non-zero multiple of the snap grid
    And dragging the 3D part transform gizmo records 1 history snapshot

  @gui
  Scenario: Undoing a snapped 3D part transform gizmo drag reverts the part X translation in 1 step
    Given an open desktop workspace
    And a workspace project containing a placed part and a reusable keep-out region
    And the 3D part transform gizmo has been dragged with grid snapping
    When I invoke undo
    Then the placed part X translation returns to its pre-drag value

  @gui
  Scenario: Dragging the 3D part transform gizmo with Shift snap-bypass applies fractional translation
    Given an open desktop workspace
    And a workspace project containing a placed part and a reusable keep-out region
    When I drag the 3D part transform gizmo with Shift snap-bypass
    Then the placed part moves off the snap grid

  @gui
  Scenario: Rotating the 3D part transform gizmo around Z updates part Z rotation
    Given an open desktop workspace
    And a workspace project containing a placed part and a reusable keep-out region
    When I rotate the 3D part transform gizmo around Z
    Then the placed part rotates measurably around Z

  @gui
  Scenario: Editing clearances in the Keep-Out Inspector persists the updated radial clearance
    Given an open desktop workspace
    And a workspace project containing a placed part and a reusable keep-out region
    When I edit clearances in the Keep-Out Inspector
    Then the Keep-Out Inspector renders with 0 exotic glyphs and updates the region radial clearance

  @gui
  Scenario Outline: Interacting with the <overlay> viewport overlay updates viewport or setup state
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I exercise the <overlay> viewport overlay
    Then the <overlay> viewport overlay renders with 0 exotic glyphs and updates the expected <overlay> state

    Examples:
      | overlay      |
      | wcs-27pt     |
      | viewcube-top |
      | reach-legend |

  @gui
  Scenario: Placing a manual holding tab in the 3D viewport adds a manual tab anchor to the contour operation
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And a tabbed contour operation is ready for manual holding tab placement
    When I place a manual holding tab on the contour in the 3D viewport
    Then the contour operation contains 1 manual holding tab

  @gui
  Scenario: Removing a placed manual holding tab in the 3D viewport clears the contour manual tab anchors
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And a tabbed contour operation is ready for manual holding tab placement
    And a manual holding tab has been placed on the contour in the 3D viewport
    When I remove the manual holding tab from the contour in the 3D viewport
    Then the contour operation contains 0 manual holding tabs
