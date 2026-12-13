@workspace
Feature: Desktop Workspace Panes, Backplot Inspector, Shortcuts, Welcome Dialog, Gizmos, and Viewport Overlays
  As a CNC Machinist
  I want simulation playback, G-code preview, diagnostics filtering, Backplot Inspector overrides, Command Palette and keyboard shortcuts, Welcome sample launching, 3D part transform gizmos, Keep-Out Inspector edits, and viewport overlays to behave smoothly and reversibly
  So that I can inspect simulations, navigate the workspace quickly, and position parts and holding tabs interactively without surprises

  @ignore @gui
  Scenario: Simulation Timeline playback and metrology, CAM G-Code Preview, and Diagnostics Log filtering and clearing operate smoothly in workspace panes
    Given an open desktop workspace
    And a workspace project with generated toolpaths, simulation results, posted G-code, and diagnostic messages
    When I inspect the simulation-hud tab for the active workspace
    And I inspect the gcode-preview tab for the active workspace
    And I inspect the diagnostics-log tab for the active workspace
    Then simulation timeline playback and scrubbing report consistent metrology, G-code preview displays the posted program, and the Diagnostics Log filters and clears cleanly

  @ignore @gui
  Scenario: Backplot Inspector overrides tool and stock settings, re-verifies external G-code, and exits Backplot Mode without mutating the open project
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I inspect the backplot-inspector tab for the active backplot
    Then overriding tool and stock settings re-verifies the external G-code cleanly and exiting Backplot Mode restores the open project unmodified

  @ignore @gui
  Scenario: Command Palette, global keyboard shortcuts, menus, toolbar, Shortcuts Cheatsheet, About dialog, and Escape cancellation cascade respond reliably
    Given an open desktop workspace
    When I open the command-palette dialog in the desktop interface
    And I open the shortcuts-cheatsheet dialog in the desktop interface
    And I open the about dialog in the desktop interface
    And I trigger the command-palette-and-escape-cascade workspace shortcut
    Then Command Palette actions, keyboard shortcuts, top menus, toolbar actions, help dialogs, and the Escape cancellation cascade execute cleanly

  @ignore @gui
  Scenario: Welcome dialog opens a built-in sample project into the workspace, tracks recent projects, and fits the 3D viewport camera
    Given an open desktop workspace
    When I open the welcome-modal dialog in the desktop interface
    Then launching a built-in sample from the Welcome dialog loads the project cleanly, records it in recent projects, and fits the 3D viewport camera

  @ignore @gui
  Scenario: Dragging a placed part with the 3D translate and rotate transform gizmo supports snap, snap-bypass, single atomic Undo, and Keep-Out Inspector clearance edits
    Given an open desktop workspace
    And a workspace project containing a placed part and a reusable keep-out region
    When I trigger the part-gizmo-translate-rotate workspace shortcut
    And I invoke undo
    And I inspect the keepout-inspector tab for the active keep-out-region
    Then dragging the 3D part transform gizmo honors snapping and snap-bypass, reverts in a single atomic Undo, and updates keep-out clearances cleanly

  @ignore @gui
  Scenario: Viewport overlays support picking stock corners on the 27-point origin overlay, orienting via ViewCube, inspecting the reach legend, and placing manual holding tabs interactively
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I trigger the viewport-overlays-and-tab-pick workspace shortcut
    Then picking a stock corner on the 27-point origin overlay updates the work coordinate origin, ViewCube snaps the camera orientation, the reach legend displays accurately, and manual holding tabs attach cleanly
