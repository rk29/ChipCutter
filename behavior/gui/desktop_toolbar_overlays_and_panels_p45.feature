@gui
Feature: Desktop quick toolbar, rotary and GPU viewport overlays, specialty inspector cards, and panel controls
  As a CNC Machinist
  I want the quick toolbar, built-in sample loaders, offscreen GPU and rotary viewport overlays, specialty inspector cards, Project Browser model and tool sections, Settings MCP controls, Post Profile and Backplot inspectors, and live GUI bridge focus and jobs to work predictably
  So that every desktop CAM workflow renders with plain ASCII glyphs and stable layout

  Scenario: Quick toolbar buttons, cancel generation log, and Revision v2 reload banner update workspace state
    Given an open desktop workspace
    When I invoke quick toolbar actions, cancel generation, and reload Revision v2
    Then the quick toolbar creates a sketch and at least 2 operations
    And generation cancellation is logged with the reload banner rendered
    And the quick toolbar renders with 0 exotic glyphs

  Scenario: Built-in pure-2D and 3D catalog sample loaders populate workspace models and sketches
    Given an open desktop workspace
    When I load all built-in pure-2D and 3D catalog sample demos
    Then at least 5 pure-2D demos and 2 3D catalog samples load with 0 exotic glyphs

  Scenario: Offscreen 3D viewport renders GPU heightfield stock, specialty cutter assemblies, and 6 measurement HUD cards
    Given an open desktop workspace
    When I capture offscreen GPU heightfield stock, 10 specialty cutter meshes, and 6 measurement HUD cards
    Then GPU heightfield renders distinct non-blank pixels, at least 10 cutters render, and all 6 measurement HUD cards render with 0 exotic glyphs

  Scenario: Offscreen 3D viewport renders rotary sector boundary previews and GPU cylindrical stock
    Given an open desktop workspace
    When I capture offscreen rotary sector boundary previews and GPU cylindrical stock
    Then both rotary sector and GPU cylindrical captures render non-blank pixels distinct from the baseline

  Scenario Outline: Operation Inspector renders the <card> specialty card with zero exotic glyphs
    Given an open desktop workspace
    When I inspect the <card> card in the Operation Inspector
    Then the Operation Inspector renders the <card> specialty card controls with 0 exotic glyphs

    Examples:
      | card              |
      | indexed-rotary    |
      | feed-optimization |
      | avoid-keepout     |
      | slot-undercut     |
      | dovetail          |
      | deburr-3d         |

  Scenario: Project Browser models and tools sections render multi-body assemblies, fixture and transform badges, and tool catalogs
    Given an open desktop workspace
    When I inspect multi-body STEP assemblies, badges, and tools sections in the Project Browser
    Then Project Browser renders multi-body rows with Fixture and Xf badges
    And Project Browser renders the Models add menu and Project Tools
    And Project Browser sections render with 0 exotic glyphs

  Scenario: Application Settings MCP client guides and Project Properties custom materials render with stable layout
    Given an open desktop workspace
    When I open MCP Server settings, generate a token, and inspect a custom workpiece material
    Then Application Settings stays within 1 px drift across 10 frames
    And Application Settings renders MCP guides and a generated token
    And Project Properties displays the custom material with 0 exotic glyphs

  Scenario: Post Profile Inspector clones a 4-axis profile and renders all 4 editable tabs within 1 px drift
    Given an open desktop workspace
    When I clone a 4-axis post profile and visit all 4 Post Profile Inspector tabs
    Then Post Profile Inspector stays within 1 px drift across 10 frames, clones the profile, and renders all 4 tabs with 0 exotic glyphs

  Scenario: Standalone G-Code Backplot Inspector renders the backplot banner and all 4 stock modes
    Given an open desktop workspace
    When I open standalone G-code backplot and cycle all 4 Backplot stock modes
    Then the backplot banner and all 4 stock modes render with 0 exotic glyphs

  Scenario: Multi-tool split G-Code Preview renders split file tabs and triggers the export gate
    Given an open desktop workspace
    When I preview split-by-tool G-code for a multi-tool setup and click Export
    Then split-by-tool G-Code Preview tabs render and the export gate populates cached files with 0 exotic glyphs

  Scenario: Live GUI automation bridge focuses all 7 entity kinds and runs background generation, simulation, and export jobs
    Given an open desktop workspace
    When I run live GUI bridge focus, generation, and export jobs
    Then all 7 live GUI bridge focus targets succeed
    And background jobs emit STL, report, and G-code files
    And the finish breakdown renders with 0 exotic glyphs

  Scenario: Viewport Lay Flat face picks and Align Edge picks orient single-part and multi-part setups
    Given an open desktop workspace
    When I apply Lay Flat and Align Edge viewport picks across setups
    Then single-part Lay Flat and Align Edge orientation picks apply
    And multi-part Lay Flat and Align Edge orientation picks apply
    And viewport orientation picks push at least 2 history entries with 0 exotic glyphs

  Scenario: Undoing a viewport orientation pick decrements document history depth by 1
    Given an open desktop workspace
    And single-part and multi-part viewport Lay Flat and Align Edge picks have been applied
    When I invoke undo
    Then undoing the viewport orientation pick decrements history depth by 1

  Scenario: Command Palette commands, bottom status bar controls, and Diagnostics Log severity filters update workspace state
    Given an open desktop workspace
    When I execute Command Palette commands, inspect the bottom status bar, and filter Diagnostics Log severities
    Then at least 40 Command Palette commands run and create 15 operations
    And the bottom status bar and 4 workspace modes render
    And at least 2 Diagnostics Log filters toggle with 0 exotic glyphs

  Scenario Outline: Interactive <modal> modal option toggles update previews with stable layout
    Given an open desktop workspace
    When I toggle options in the <modal> modal dialog
    Then the <modal> modal dialog renders its option previews within 1 px drift and 0 exotic glyphs

    Examples:
      | modal         |
      | soft-jaw      |
      | fixture-plate |
      | vector-import |
