@gui
Feature: Desktop quick toolbar, rotary and GPU viewport overlays, specialty inspector cards, and panel controls
  As a CNC Machinist
  I want the quick toolbar, built-in sample loaders, offscreen GPU and rotary viewport overlays, specialty inspector cards, Project Browser model and tool sections, Settings MCP controls, Post Profile and Backplot inspectors, and live GUI bridge focus and jobs to work cleanly
  So that every desktop CAM workflow renders accurately with plain ASCII glyphs and stable layout

  Scenario: Quick toolbar dropdowns, revision reload banners, and built-in sample loaders update the workspace cleanly
    Given an open desktop workspace
    When I exercise the desktop quick toolbar actions, revision reload banner, and pure-2D and 3D sample loaders
    Then the desktop quick toolbar actions, revision reload banner, and built-in sample loaders succeed with zero exotic glyphs

  Scenario: Offscreen 3D viewport renders rotary sector previews, GPU heightfield and cylindrical stock, specialty cutter meshes, and measurement HUD cards
    Given an open desktop workspace
    When I render rotary sector boundary previews, GPU heightfield and cylindrical stock, specialty cutter assemblies, and exact measurement HUD cards
    Then the offscreen viewport renders distinct rotary sector, GPU stock, cutter assembly, and measurement readout visuals cleanly

  Scenario: Operation Inspector renders indexed 3+1, undercut, dovetail, 3D deburr, and feed-optimization cards cleanly
    Given an open desktop workspace
    When I inspect indexed rotary, slot undercut, dovetail, 3D deburr, and feedrate-optimization cards in the Operation Inspector
    Then the Operation Inspector specialty and feed-optimization cards render controls and warnings cleanly with zero exotic glyphs

  Scenario: Project Browser models and tools sections render multi-body assemblies, fixture and transform badges, and tool catalogs cleanly
    Given an open desktop workspace
    When I inspect multi-body STEP assemblies, fixture and transform badges, and preferred versus other tools in the Project Browser
    Then the Project Browser models and tools sections render every assembly body, badge, and tool group cleanly

  Scenario: Application Settings MCP server setup, Project Properties custom materials, and Post Profile Inspector tabs edit safely
    Given an open desktop workspace
    When I configure MCP server settings, edit custom workpiece materials in Project Properties, and inspect all Post Profile tabs
    Then MCP server configuration, custom material properties, and cloned Post Profile tab edits apply cleanly with stable modals

  Scenario: Standalone G-Code Backplot Inspector stock modes and G-Code Preview controls operate accurately
    Given an open desktop workspace
    When I switch standalone Backplot stock modes between auto, fixed box, fixed bounds, and cylinder and exercise G-Code Preview controls
    Then standalone Backplot stock modes and G-Code Preview controls update cleanly with zero exotic glyphs

  Scenario: Live GUI automation bridge focuses every workspace entity kind and runs background export and simulation jobs cleanly
    Given an open desktop workspace
    When I focus every workspace entity kind and run live GUI bridge generation, simulation, and export jobs
    Then the live GUI automation bridge focuses every entity kind and completes background jobs cleanly

  Scenario: Viewport face-pick Lay Flat and edge-pick Align Edge orient single-part and multi-part setups accurately
    Given an open desktop workspace
    When I apply viewport Lay Flat face picks and Align Edge picks across single-part and multi-part setups
    Then single-part and multi-part setup orientations update with atomic undo and zero exotic glyphs

  Scenario: Command Palette commands, bottom status bar controls, and Diagnostics Log severity filters operate across the full workspace
    Given an open desktop workspace
    When I execute Command Palette operations and view toggles, inspect bottom status bar controls, and filter Diagnostics Log severities
    Then Command Palette commands, bottom status bar controls, and Diagnostics Log filtering respond cleanly with zero exotic glyphs

  Scenario: Interactive Soft Jaw, Fixture Plate, and Vector Import wizard option toggles update previews cleanly
    Given an open desktop workspace
    When I toggle Soft Jaw, Fixture Plate, and Vector Import modal options across metric, imperial, and DXF or SVG modes
    Then Soft Jaw, Fixture Plate, and Vector Import modals update previews with stable layout and zero exotic glyphs
