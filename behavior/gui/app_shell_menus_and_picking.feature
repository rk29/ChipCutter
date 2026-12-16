@gui @workspace
Feature: Desktop Shell Menus, Workspace Panes, Async File Loading, and 3D Viewport Picking
  As a CNC Machinist
  I want desktop menus, workspace dock panes, asynchronous file loaders, interactive 3D viewport picking, live automation controls, and the sample gallery to respond reliably
  So that I can author, inspect, and troubleshoot multi-operation machining projects interactively without freezes or silent failures

  Scenario: Opening top desktop menus, invoking workspace commands, and updating project properties works cleanly
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I open the top desktop menus, invoke workspace commands, and update project properties
    Then the menu actions, operation commands, display toggles, project properties, and close guard update cleanly with stable layout

  Scenario: Switching workspace dock panes, inspector modes, machinability diagnostics, and backplot views renders cleanly
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I switch across workspace dock panes, inspector modes, diagnostics, and backplot views
    Then every dock pane, inspector view, machinability diagnostics table, and backplot view renders cleanly with stable layout

  Scenario: Asynchronously loading valid and damaged project, CAD, mesh, and bundle files updates the workspace or reports clear errors
    Given an open desktop workspace
    When I asynchronously load valid project, CAD, mesh, and bundle files as well as damaged inputs
    Then valid files load into the workspace asynchronously while damaged or missing files report clear errors without crashing

  Scenario: Picking faces, edges, loops, holes, sketches, holding tabs, measurements, and transform handles in the 3D viewport updates active targets
    Given an open desktop workspace
    When I interactively hover and pick faces, edges, loops, holes, sketches, tabs, measurements, and transform handles in the 3D viewport
    Then every 3D viewport pick mode, holding-tab placement, measurement readout, and transform handle drag updates the active workspace cleanly

  Scenario: External automation controls focus workspace items, toggle viewport display modes, verify G-code backplot, and reject invalid requests
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the local automation server is configured for local mode
    And the local automation server is running
    When I connect 1 external automation agent to the running automation server
    And the connected automation agent focuses workspace items, toggles viewport display modes, opens G-code backplot, and sends invalid requests
    Then the automation controls focus every item kind, switch viewport modes, verify backplot G-code, and reject every invalid request cleanly

  Scenario: Browsing the Welcome screen and filtering the Sample Projects Gallery loads a sample workspace
    Given an open desktop workspace
    When I browse the Welcome screen, filter the Sample Projects Gallery, and open a sample project
    Then the Welcome screen and Sample Projects Gallery maintain stable layout and load the chosen sample into the workspace
