@gui @workspace
Feature: Desktop 3D Camera Navigation, Interactive Placement, Sketch Drawing, Preferences, and Workspace Panels
  As a CNC Machinist
  I want standard camera views, mouse navigation presets, keyboard browser navigation, interactive face and edge alignment, click-to-place workholding, interactive 2D sketch drawing, saved preferences, Command Palette actions, Post-Processor tabs, About details, simulation metrology cards, and backplot diagnostic jumps to behave predictably
  So that every everyday desktop interaction feels direct, reversible, and visually stable

  @ignore
  Scenario: Switching standard camera views and toggling perspective and orthographic projection updates the 3D viewport orientation
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I cycle through standard camera views and toggle projection mode in the 3D viewport
    Then each standard camera view aligns the 3D viewport accurately and toggles between perspective and orthographic projection

  @ignore
  Scenario: Orbiting, panning, and zooming the 3D viewport honors every supported mouse navigation preset
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I orbit, pan, and zoom the 3D viewport using each supported mouse navigation preset
    Then every mouse navigation preset updates the 3D viewport camera orientation, target, and zoom distance cleanly

  @ignore
  Scenario: Navigating the Project Browser tree with keyboard arrows, expand, collapse, rename, and delete shortcuts updates focus safely
    Given an open desktop workspace
    And an open project with inspector-selection-hierarchy in the Project Browser
    When I navigate, expand, collapse, rename, and delete rows in the Project Browser using keyboard shortcuts
    Then keyboard navigation updates Project Browser selection, row expansion, and edits cleanly without losing layout stability

  @ignore
  Scenario: Orienting a part and raw stock by picking a planar face to lay flat and an edge to align updates setup orientation cleanly
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I pick a part face to lay flat and a part edge to align in the 3D viewport
    Then the setup orientation aligns the picked face upward and the picked edge along the target axis

  @ignore
  Scenario: Placing toe clamps and cylindrical keep-out regions interactively on the 3D viewport attaches them to the active setup
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I place a toe clamp and a cylindrical keep-out region interactively in the 3D viewport
    Then the active setup contains the placed toe clamp and cylindrical keep-out region at the clicked locations

  @ignore
  Scenario: Drawing rectangle, circle, slot, polygon, and bolt-circle shapes interactively in the 2D sketch editor builds valid sketch geometry
    Given an open desktop workspace
    And an open project with sketch in the Project Browser
    When I draw rectangle, circle, slot, polygon, and bolt-circle shapes interactively in the 2D sketch editor
    Then the active 2D sketch stores all five drawn shape entities with valid closed geometry and stable panel layout

  @ignore
  Scenario: Saving desktop preferences persists theme and display unit choices across reload and resetting workspace layout restores default panels
    Given an open desktop workspace
    When I change theme and display unit preferences, save preferences, and reset the workspace layout
    Then reloading saved desktop preferences preserves the theme and display unit choices and default workspace panel proportions are restored

  @ignore
  Scenario: Running actions from the Command Palette and browsing Post-Processor profile tabs execute cleanly with stable layout
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I search and execute a workspace action from the Command Palette and browse every Post-Processor profile tab
    Then the Command Palette action takes effect and every Post-Processor profile tab renders cleanly with stable layout

  @ignore
  Scenario: Opening the About dialog displays application version, build, and license details with stable layout
    Given an open desktop workspace
    When I open the About ChipCutter dialog
    Then the About dialog displays the application version, platform, and license details with stable layout

  @ignore
  Scenario: Reviewing a multi-setup stock simulation displays setup timeline entries and metrology summary cards consistently
    Given an open desktop workspace
    And the workspace contains multi-setup stock simulation and metrology results
    When I review the multi-setup simulation timeline and metrology summary cards
    Then the simulation panel displays per-setup progress cards and consistent metrology readouts with stable layout

  @ignore
  Scenario: Inspecting standalone backplot diagnostics highlights the offending line in the G-code preview
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I select a diagnostic entry in the standalone backplot diagnostics panel
    Then the G-code preview jumps to and highlights the offending line cleanly with stable layout
