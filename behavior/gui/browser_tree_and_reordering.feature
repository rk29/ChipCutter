@gui @browser
Feature: Project Browser Selection and Drag-and-Drop Reordering
  As a CNC Machinist
  I want selecting items in the Project Browser to focus the right inspector panel and drag-and-drop reordering to stay strictly inside reorderable sections
  So that I can navigate and organize my setups, operations, sketches, keep-out regions, and fixtures accurately

  Scenario: Selecting items in the Project Browser focuses the corresponding inspector panel
    Given an open project in the Project Browser containing a model, sketch, keep-out region, tool, setup, fixture, and operation
    When I select each item row in the Project Browser
    Then each browser selection focuses the corresponding inspector panel and displays its controls

  Scenario: Drag-and-drop reordering in the Project Browser stays confined to reorderable sections and rejects cross-section drops
    Given an open project with multiple setups, operations, sketches, keep-out regions, and fixtures in the Project Browser
    When I reorder items within their own sections and attempt cross-section drops in the Project Browser
    Then same-section drag-and-drop reordering updates order while preserving selection focus and every cross-section drop is rejected
