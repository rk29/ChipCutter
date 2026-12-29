@gui @workspace
Feature: Desktop Shell Menus, Workspace Panes, Async File Loading, and 3D Viewport Picking
  As a CNC Machinist
  I want desktop menus, workspace dock panes, asynchronous file loaders, interactive 3D viewport picking, live automation controls, and the sample gallery to respond reliably
  So that I can author, inspect, and troubleshoot multi-operation machining projects interactively without freezes or silent failures

  Scenario: Opening top desktop menus and invoking Setup and View menu actions updates workspace state
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I exercise all 8 top desktop menus with Setup and View actions
    Then all 8 top desktop menus open
    And Setup menu actions add a setup and sketch with logged validation
    And Ghost Part view toggles take effect
    And the top menus render with 0 exotic glyphs

  Scenario: Running operation palette commands, display toggles, and Project Properties edits updates the workspace
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I run operation palette commands, update Project Properties, and trigger the unsaved close prompt
    Then at least 15 operations are added with duplication and reorder succeeding
    And Project Properties edits persist within 1 px drift
    And the unsaved close guard dialog opens
    And the workspace commands render with 0 exotic glyphs

  Scenario: Undoing a deleted operation restores the prior operation count
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the focused operation has been deleted via the DeleteSelected palette command
    When I invoke undo
    Then undoing the deleted operation restores the prior operation count

  Scenario: Switching workspace dock panes, inspector modes, and machinability diagnostics renders within 1 px drift
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I switch across all 6 dock panes, 8 inspector modes, and Diagnostics Machinability fixes
    Then all 6 dock panes and 8 inspector modes render
    And workspace dock height drift stays within 1 px across 10 frames
    And the workspace dock panes render with 0 exotic glyphs

  Scenario: Opening standalone G-code backplot renders all 4 backplot workspace panes
    Given an open desktop workspace
    When I open inline G-code in standalone backplot mode and render all 4 backplot panes
    Then all 4 backplot workspace panes render non-empty text with 0 exotic glyphs

  Scenario: Asynchronously loading valid STEP, project, bundle, and mesh files populates the workspace
    Given an open desktop workspace
    When I asynchronously load valid CAD, project, and mesh files into the workspace
    Then asynchronous STEP load, second part addition, and associative reload succeed
    And asynchronous saved project load and bundle unpack succeed
    And asynchronous mesh load and unit reload succeed

  Scenario Outline: Asynchronously loading a <asset> input reports an error without crashing
    Given an open desktop workspace
    When I asynchronously load a <asset> input in the desktop workspace
    Then the desktop workspace reports an error for the <asset> input without crashing

    Examples:
      | asset               |
      | missing-step        |
      | corrupt-mesh        |
      | malformed-project   |
      | invalid-builtin-uri |

  Scenario: Picking CAD faces, edges, loops, chains, and holes updates WCS and operation targets
    Given an open desktop workspace
    When I pick CAD geometry for Inspect, Setup WCS, and 2.5D operation targets
    Then Inspect and Setup WCS Z/X/XY/Origin picks update
    And operation face, loop, chain, and hole picks update
    And CAD geometry picking renders with 0 exotic glyphs

  Scenario: Picking sketch host faces, keep-outs, holding tabs, measurements, and transform gizmos updates workspace state
    Given an open desktop workspace
    When I pick interactive sketch, workholding, and gizmo targets in the viewport
    Then sketch faces, keep-outs, holding tabs, measurement, gizmo hover, clamps, and 6 sketch tools update with 0 exotic glyphs

  Scenario: Connected automation agent focuses workspace items, toggles viewport modes, and opens G-code backplot
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent focuses all 8 workspace kinds, toggles viewport heatmaps, and opens G-code backplot
    Then all 8 workspace item kinds focus successfully
    And viewport visibility heatmaps and camera updates succeed
    And the workspace is currently in G-code backplot mode

  Scenario: Exiting G-code backplot mode restores the CAM project workspace
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    And the local automation server has 1 active connection
    And the connected automation agent has opened G-code backplot in the workspace
    When I exit G-code backplot mode in the desktop workspace
    Then the workspace is currently in CAM project mode

  Scenario: Connected automation agent receives structured errors for invalid GUI tool requests
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent sends 17 invalid GUI automation requests
    Then all 17 invalid GUI automation requests are rejected with structured JSON-RPC errors

  Scenario: Browsing the Welcome screen and filtering the Sample Projects Gallery loads a sample workspace
    Given an open desktop workspace
    When I browse the Welcome screen, filter the Sample Projects Gallery, and open a sample project
    Then the Welcome screen and Sample Gallery stay within 1 px drift across 10 frames
    And the selected sample setup loads into the workspace
