@gui @browser
Feature: Project Browser Selection and Drag-and-Drop Reordering
  As a CNC Machinist
  I want selecting items in the Project Browser to focus the right inspector panel and drag-and-drop reordering to stay strictly inside reorderable sections
  So that I can navigate and organize my setups, operations, sketches, keep-out regions, and fixtures accurately

  Scenario: Selecting items in the Project Browser focuses the corresponding inspector panel
    Given an open project with inspector-selection-hierarchy in the Project Browser
    When I select each item row in the Project Browser
    Then each browser selection focuses the corresponding inspector panel and displays its controls

  Scenario: Same-section drag-and-drop reordering in the Project Browser updates item order and preserves selection focus
    Given an open project with multiple-reorderable-sections in the Project Browser
    When I reorder items within their own sections in the Project Browser
    Then same-section drag-and-drop reordering updates item order
    And same-section drag-and-drop reordering preserves selection focus

  Scenario: Cross-section drag-and-drop attempts in the Project Browser are rejected without changing section order
    Given an open project with multiple-reorderable-sections in the Project Browser
    When I attempt cross-section drops between unrelated Project Browser sections
    Then every cross-section drop in the Project Browser is rejected
