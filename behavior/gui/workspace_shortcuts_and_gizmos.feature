@workspace
Feature: Desktop Workspace Panes, Backplot Inspector, Shortcuts, Welcome Screen, Gizmos, and Viewport Overlays
  As a CNC Machinist
  I want simulation playback, G-code preview, diagnostics filtering, Backplot Inspector overrides, Command Palette and keyboard shortcuts, Welcome sample launching, 3D part transform gizmos, Keep-Out Inspector edits, and viewport overlays to behave smoothly and reversibly
  So that I can inspect simulations, navigate the workspace quickly, and position parts and holding tabs interactively without surprises

  @gui
  Scenario: Simulation Timeline playback and metrology, CAM G-Code Preview, and Diagnostics Log filtering and clearing operate smoothly in workspace panes
    Given an open desktop workspace
    And a workspace project with generated toolpaths, simulation results, posted G-code, and diagnostic messages
    When I scrub the Simulation Timeline pane, review the G-Code Preview pane, and filter and clear the Diagnostics Log pane
    Then simulation timeline playback and scrubbing report consistent metrology, G-code preview displays the posted program, and the Diagnostics Log filters and clears cleanly

  @gui
  Scenario: Backplot Inspector overrides tool and stock settings, re-verifies external G-code, and exits Backplot Mode without mutating the open project
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I override tool and stock settings in the Backplot Inspector, re-verify the external G-code, and exit Backplot Mode
    Then overriding tool and stock settings re-verifies the external G-code cleanly and exiting Backplot Mode restores the open project unmodified

  @gui
  Scenario: Command Palette, global keyboard shortcuts, menus, toolbar, Shortcuts Cheatsheet, About dialog, and Escape cancellation cascade respond reliably
    Given an open desktop workspace
    When I open the Command Palette, Shortcuts Cheatsheet, and About dialogs and exercise top menus, keyboard shortcuts, and the Escape cancellation cascade
    Then Command Palette actions, keyboard shortcuts, top menus, toolbar actions, help dialogs, and the Escape cancellation cascade execute cleanly

  @gui
  Scenario: Welcome screen opens a built-in sample project into the first workspace tab, tracks recent projects, and fits the 3D viewport camera
    Given a freshly launched desktop workspace with no open project tabs
    When I launch a built-in sample project from the main-window Welcome screen
    Then launching a built-in sample from the Welcome screen creates the first workspace tab, loads the project cleanly, records it in recent projects, and fits the 3D viewport camera

  @gui
  Scenario: Dragging a placed part with the 3D translate and rotate transform gizmo supports snap, snap-bypass, single atomic Undo, and Keep-Out Inspector clearance edits
    Given an open desktop workspace
    And a workspace project containing a placed part and a reusable keep-out region
    When I drag the 3D part transform gizmo with grid snapping
    And I invoke undo
    And I drag the 3D part transform gizmo with Shift snap-bypass and rotate around Z
    And I edit clearances in the Keep-Out Inspector
    Then dragging the 3D part transform gizmo honors snapping and snap-bypass, reverts in a single atomic Undo, and updates keep-out clearances cleanly

  @gui
  Scenario: Viewport overlays support picking stock corners on the 27-point origin overlay, orienting via ViewCube, inspecting the reach legend, and placing manual holding tabs interactively
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I pick a stock corner on the 27-point origin overlay, snap the ViewCube, inspect the reach legend, and place and remove a manual holding tab
    Then picking a stock corner on the 27-point origin overlay updates the work coordinate origin, ViewCube snaps the camera orientation, the reach legend displays accurately, and manual holding tabs attach cleanly
